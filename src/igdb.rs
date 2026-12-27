//! IGDB (api-docs.igdb.com): a game's page and cover, for its title. IGDB's API takes a Twitch app's client ID
//! and a token for it, which the app's secret gets from Twitch.

use serde_json::Value;
use std::time::{Duration, Instant};

/// IGDB's platform id for the Nintendo 64.
const NINTENDO_64: u32 = 4;
/// How alike a title and IGDB's name for a game must be for the game to be taken as that one.
pub const MINIMUM_MATCH: f64 = 0.8;
const TIMEOUT: Duration = Duration::from_secs(10);

/// A game on IGDB.
#[derive(Clone, Debug, PartialEq)]
pub struct Game {
    pub name: String,
    /// Its page.
    pub url: Option<String>,
    /// Its box art.
    pub cover: Option<String>,
    /// How alike the title looked up and its name (or another name it has) are, 0 to 1.
    pub matched: f64,
}

pub struct Igdb {
    client_id: String,
    client_secret: String,
    agent: ureq::Agent,
    /// Twitch's token, and when to get another.
    token: Option<(String, Instant)>,
}

impl Igdb {
    pub fn new(client_id: &str, client_secret: &str) -> Igdb {
        let agent = ureq::Agent::config_builder().timeout_global(Some(TIMEOUT)).build().into();
        Igdb { client_id: client_id.into(), client_secret: client_secret.into(), agent, token: None }
    }

    pub fn has_keys(&self, client_id: &str, client_secret: &str) -> bool {
        self.client_id == client_id && self.client_secret == client_secret
    }

    /// IGDB's Nintendo 64 game likest `title`, however alike that is; None if its search finds none.
    pub fn closest(&mut self, title: &str) -> Result<Option<Game>, String> {
        // Its search's syntax has no escapes: a title's quotes go.
        let query = format!(
            "search \"{}\"; fields name,url,cover.image_id,alternative_names.name; where platforms = ({NINTENDO_64}); limit 10;",
            title.replace(['"', '\\'], "")
        );
        let mut retried = false;
        loop {
            let token = self.token()?;
            let response = self
                .agent
                .post("https://api.igdb.com/v4/games")
                .header("Client-ID", &self.client_id)
                .header("Authorization", &format!("Bearer {token}"))
                .send(&query);
            match response {
                Ok(mut response) => {
                    let text = response.body_mut().read_to_string().map_err(|e| format!("IGDB: {e}"))?;
                    let found: Value = serde_json::from_str(&text).map_err(|e| format!("IGDB: {e}"))?;
                    return Ok(closest(&found, title));
                }
                // a token Twitch has taken back
                Err(ureq::Error::StatusCode(401)) if !retried => {
                    self.token = None;
                    retried = true;
                }
                Err(e) => return Err(format!("IGDB: {e}")),
            }
        }
    }

    fn token(&mut self) -> Result<String, String> {
        if let Some((token, until)) = &self.token
            && Instant::now() < *until
        {
            return Ok(token.clone());
        }
        let response = self
            .agent
            .post("https://id.twitch.tv/oauth2/token")
            .query("client_id", &self.client_id)
            .query("client_secret", &self.client_secret)
            .query("grant_type", "client_credentials")
            .send_empty();
        let text = match response {
            Ok(mut response) => response.body_mut().read_to_string().map_err(|e| format!("Twitch: {e}"))?,
            Err(ureq::Error::StatusCode(400 | 401 | 403)) => return Err("Twitch refused the client ID and secret in the settings file".into()),
            Err(e) => return Err(format!("Twitch: {e}")),
        };
        let answer: Value = serde_json::from_str(&text).map_err(|e| format!("Twitch: {e}"))?;
        let token = answer["access_token"].as_str().ok_or("Twitch gave no token")?.to_string();
        let lifetime = answer["expires_in"].as_u64().unwrap_or(3600);
        self.token = Some((token.clone(), Instant::now() + Duration::from_secs(lifetime.saturating_sub(60))));
        Ok(token)
    }
}

/// The game in IGDB's answer (`found`, its games) likest `title`: the first, of those as alike.
pub fn closest(found: &Value, title: &str) -> Option<Game> {
    let games = found.as_array()?.iter().filter_map(|game| {
        let name = game["name"].as_str()?;
        let others = game["alternative_names"].as_array().into_iter().flatten().filter_map(|other| other["name"].as_str());
        let matched = std::iter::once(name).chain(others).map(|n| similarity(title, n)).fold(0.0, f64::max);
        let cover = game["cover"]["image_id"].as_str().map(|id| format!("https://images.igdb.com/igdb/image/upload/t_cover_big/{id}.jpg"));
        Some(Game { name: name.to_string(), url: game["url"].as_str().map(String::from), cover, matched })
    });
    games.reduce(|best, game| if game.matched > best.matched { game } else { best })
}

/// How alike two titles are, 0 to 1: 1 less their edit distance over the longer one's length, as compared in
/// lowercase without accents or punctuation. Titles whose numbers differ aren't alike at all: Mario Party 2
/// isn't Mario Party 3, though their letters nearly are.
pub fn similarity(a: &str, b: &str) -> f64 {
    let (a, b) = (simplified(a), simplified(b));
    if numbers(&a) != numbers(&b) {
        return 0.0;
    }
    let longer = a.len().max(b.len());
    if longer == 0 {
        return 0.0;
    }
    1.0 - distance(&a, &b) as f64 / longer as f64
}

/// A title in lowercase, its accents off, & as "and", and anything else that isn't a letter or digit a space,
/// one between words.
fn simplified(title: &str) -> Vec<char> {
    let mut text = String::new();
    for c in title.to_lowercase().replace('&', " and ").chars() {
        let plain = match c {
            'à'..='å' => 'a',
            'ç' => 'c',
            'è'..='ë' => 'e',
            'ì'..='ï' => 'i',
            'ñ' => 'n',
            'ò'..='ö' | 'ø' => 'o',
            'ù'..='ü' => 'u',
            'ý' | 'ÿ' => 'y',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        };
        text.push(plain);
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().collect()
}

/// The numbers in a simplified title.
fn numbers(title: &[char]) -> Vec<String> {
    let text: String = title.iter().collect();
    text.split(|c: char| !c.is_ascii_digit()).filter(|n| !n.is_empty()).map(String::from).collect()
}

/// Levenshtein's distance: the fewest characters put in, taken out or changed to make `a` into `b`.
fn distance(a: &[char], b: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (above + 1).min(row[j] + 1).min(diagonal + usize::from(ca != cb));
            diagonal = above;
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_same_title_written_differently_is_alike() {
        assert_eq!(similarity("The Legend of Zelda: Ocarina of Time", "The Legend of Zelda: Ocarina of Time"), 1.0);
        assert_eq!(similarity("Pokemon Stadium", "Pokémon Stadium"), 1.0);
        assert_eq!(similarity("SUPER MARIO 64", "Super Mario 64"), 1.0);
        assert_eq!(similarity("Star Wars: Episode I: Racer", "Star Wars: Episode I - Racer"), 1.0);
        assert_eq!(similarity("Banjo & Kazooie", "Banjo and Kazooie"), 1.0);
        assert!(similarity("Mario no Photopi", "Mario no Photopie") > MINIMUM_MATCH);
    }

    #[test]
    fn titles_with_other_numbers_are_not_alike() {
        assert_eq!(similarity("Mario Party 2", "Mario Party 3"), 0.0);
        assert_eq!(similarity("Mario Kart 64", "Mario Kart"), 0.0);
    }

    #[test]
    fn different_games_are_not_alike_enough() {
        assert!(similarity("Super Mario 64", "Super Smash Bros.") < MINIMUM_MATCH);
        assert!(similarity("Wave Race 64", "Cruis'n USA") < MINIMUM_MATCH);
        assert_eq!(similarity("", ""), 0.0);
    }

    #[test]
    fn the_likest_game_is_taken_with_its_page_and_cover() {
        let found = json!([
            {"id": 1, "name": "Super Mario 64 DS", "url": "https://www.igdb.com/games/super-mario-64-ds"},
            {"id": 2, "name": "Super Mario 64", "url": "https://www.igdb.com/games/super-mario-64", "cover": {"id": 9, "image_id": "co721v"}},
            {"id": 3, "name": "Super Mario 64 Shindou Edition", "url": "https://www.igdb.com/games/shindou"},
        ]);
        let game = closest(&found, "Super Mario 64").unwrap();
        assert_eq!(game, Game {
            name: "Super Mario 64".into(),
            url: Some("https://www.igdb.com/games/super-mario-64".into()),
            cover: Some("https://images.igdb.com/igdb/image/upload/t_cover_big/co721v.jpg".into()),
            matched: 1.0,
        });
    }

    #[test]
    fn a_game_s_other_names_count() {
        // A Japanese release's title, which IGDB has among the game's other names.
        let found = json!([{"name": "Pocket Monsters Stadium", "alternative_names": [{"id": 1, "name": "Pokémon Stadium"}]}]);
        assert_eq!(closest(&found, "Pokemon Stadium").unwrap().matched, 1.0);
    }

    #[test]
    fn nothing_found_is_no_game() {
        assert_eq!(closest(&json!([]), "Super Mario 64"), None);
        assert_eq!(closest(&json!({"message": "?"}), "Super Mario 64"), None);
    }
}
