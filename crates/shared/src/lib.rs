use serde::{Deserialize, Serialize};
pub use uuid::Uuid;

// ───────── Allowed values: single source of truth for UI and API validation ─────────

/// How many games one profile can list.
pub const MAX_GAMES: usize = 12;
pub const RANKS: [&str; 6] = [
    "Unranked", "Bronze", "Silver", "Gold", "Platinum", "Diamond+",
];
pub const PLAYSTYLES: [&str; 5] = [
    "Chill",
    "Competitive",
    "Support main",
    "Entry fragger",
    "Strategist",
];
pub const REGIONS: [&str; 5] = ["India (IST)", "Europe (CET)", "NA East", "NA West", "SEA"];
pub const AVATARS: [&str; 12] = [
    "🦊", "👹", "🥷", "👻", "👺", "🌑", "⚡", "🌙", "🐺", "🦇", "🗡️", "🏯",
];

/// What someone wants from Tomo. Shown on their card and used for matching.
pub const LOOKING_FOR: [&str; 8] = [
    "Duo partner",
    "Full squad",
    "Ranked grind",
    "Casual games",
    "Co-op campaigns",
    "Chill voice chat",
    "Coaching",
    "Tournament team",
];
/// How many "looking for" tags one profile can pick.
pub const MAX_LOOKING_FOR: usize = 4;

/// When someone usually plays, in their own local time: (key stored in the database, label).
/// Mornings are 06-12, afternoons 12-18, evenings 18-24 and late nights 00-06.
pub const PLAY_TIMES: [(&str, &str); 8] = [
    ("weekday_morning", "Weekday mornings"),
    ("weekday_afternoon", "Weekday afternoons"),
    ("weekday_evening", "Weekday evenings"),
    ("weekday_late", "Weekday late nights"),
    ("weekend_morning", "Weekend mornings"),
    ("weekend_afternoon", "Weekend afternoons"),
    ("weekend_evening", "Weekend evenings"),
    ("weekend_late", "Weekend late nights"),
];
/// Furthest real timezones from UTC, in minutes (UTC-12:00 to UTC+14:00).
pub const MIN_UTC_OFFSET: i16 = -720;
pub const MAX_UTC_OFFSET: i16 = 840;

/// Half-hours in a week. Half-hour steps keep offsets like India's +05:30 exact.
const WEEK_SLOTS: usize = 7 * 48;

/// The half-hours of a UTC week (Monday 00:00 first) that someone plays in, as a bitset.
/// Unknown keys are ignored. Offsets are rounded to the nearest half hour.
pub fn play_slots_utc(play_times: &[String], utc_offset_minutes: i16) -> [u64; 6] {
    let mut bits = [0u64; 6];
    let offset_slots = ((utc_offset_minutes as f32) / 30.0).round() as i64;
    for key in play_times {
        let Some((days, rest)) = key.split_once('_') else {
            continue;
        };
        let day_range = match days {
            "weekday" => 0..5,
            "weekend" => 5..7,
            _ => continue,
        };
        let start_hour = match rest {
            "late" => 0,
            "morning" => 6,
            "afternoon" => 12,
            "evening" => 18,
            _ => continue,
        };
        for day in day_range {
            for half in 0..12 {
                let local = day * 48 + start_hour * 2 + half;
                // Local time = UTC + offset, so UTC = local - offset, wrapping around the week.
                let utc = (local as i64 - offset_slots).rem_euclid(WEEK_SLOTS as i64) as usize;
                bits[utc / 64] |= 1 << (utc % 64);
            }
        }
    }
    bits
}

/// Whole hours per week that two players are both usually online, across timezones.
pub fn shared_play_hours(a: &[String], a_offset: i16, b: &[String], b_offset: i16) -> u32 {
    let (x, y) = (play_slots_utc(a, a_offset), play_slots_utc(b, b_offset));
    let half_hours: u32 = x.iter().zip(y).map(|(p, q)| (p & q).count_ones()).sum();
    half_hours / 2
}

/// (key stored in the database, label shown to the user)
pub const REPORT_REASONS: [(&str, &str); 6] = [
    ("harassment", "Harassment or hate"),
    ("spam", "Spam or scam"),
    ("underage", "Appears to be under 18"),
    ("cheating", "Cheating or boosting"),
    ("inappropriate", "Inappropriate content"),
    ("other", "Something else"),
];
pub const MAX_MESSAGE_LEN: usize = 2000;

// ───────── Games (from Steam) ─────────

/// A game from Steam's catalogue. The id is Steam's own app id, which is how games are matched.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Game {
    pub app_id: u32,
    pub name: String,
    /// Where Steam keeps this game's banner, after the app id (see `is_valid_banner_path`).
    /// None means "use the classic address", which works for older games.
    #[serde(default)]
    pub banner: Option<String>,
}

/// Games that are not on Steam get ids from here up. Steam's own app ids stay far below this.
pub const OTHER_GAME_BASE: u32 = 9_000_000;

impl Game {
    /// True for the hand-picked games that are not on Steam (no banner image, styled tile instead).
    pub fn is_other(&self) -> bool {
        self.app_id >= OTHER_GAME_BASE
    }

    /// The game's banner on Steam's image host. Built from the numeric id and a path that the
    /// server has already checked, so the host can never be anything else.
    pub fn banner_url(&self) -> String {
        match &self.banner {
            Some(path) if is_valid_banner_path(path) => format!(
                "https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps/{}/{}",
                self.app_id, path
            ),
            _ => game_banner_url(self.app_id),
        }
    }
}

/// Classic banner address. Works for older games; newer ones need the path Steam reports.
pub fn game_banner_url(app_id: u32) -> String {
    format!("https://cdn.cloudflare.steamstatic.com/steam/apps/{app_id}/header.jpg")
}

/// Accepts exactly `header.jpg` or `<40 lowercase hex characters>/header.jpg`, nothing else.
pub fn is_valid_banner_path(path: &str) -> bool {
    let file = match path.split_once('/') {
        Some((hash, rest)) => {
            if hash.len() != 40
                || !hash
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return false;
            }
            rest
        }
        None => path,
    };
    file == "header.jpg"
}

// ───────── Wire types ─────────

/// Response of GET /health.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Health {
    pub status: String,
    pub database: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct User {
    pub id: Uuid,
    pub username: String,
}

/// A gamer profile as shown on a swipe card.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Profile {
    pub user_id: Uuid,
    pub display_name: String,
    pub bio: String,
    /// Emoji avatar for now; becomes an image URL once uploads exist.
    pub avatar: String,
    /// A picture (the person's Discord avatar) that is shown instead of the emoji when present.
    #[serde(default)]
    pub avatar_url: Option<String>,
    /// 0-360, tints the avatar gradient.
    pub hue: u16,
    pub games: Vec<Game>,
    pub rank: String,
    pub region: String,
    pub playstyle: String,
    pub mic: bool,
    /// Picked from LOOKING_FOR.
    #[serde(default)]
    pub looking_for: Vec<String>,
    /// Keys from PLAY_TIMES, in the player's own local time.
    #[serde(default)]
    pub play_times: Vec<String>,
    /// The player's timezone as minutes ahead of UTC (India is 330).
    #[serde(default)]
    pub utc_offset_minutes: i16,
}

/// What a user submits when creating or editing their own profile.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ProfileInput {
    pub display_name: String,
    pub bio: String,
    pub avatar: String,
    pub hue: u16,
    /// Steam app ids. The server looks up the names, so a client can't invent a game.
    pub games: Vec<u32>,
    pub rank: String,
    pub region: String,
    pub playstyle: String,
    pub mic: bool,
    /// "I am 18 or older". Required the first time a profile is created.
    pub adult_confirmed: bool,
    /// Show my Discord avatar instead of the emoji (only possible when signed in with Discord).
    #[serde(default)]
    pub use_discord_avatar: bool,
    #[serde(default)]
    pub looking_for: Vec<String>,
    #[serde(default)]
    pub play_times: Vec<String>,
    /// Detected from the browser. Minutes ahead of UTC.
    #[serde(default)]
    pub utc_offset_minutes: i16,
}

impl ProfileInput {
    /// Shared by the client (instant feedback) and the API (the real check).
    pub fn validate(&self) -> Result<(), String> {
        let name = self.display_name.trim().chars().count();
        if !(1..=32).contains(&name) {
            return Err("Display name must be 1-32 characters.".into());
        }
        if self.bio.chars().count() > 280 {
            return Err("Bio must be 280 characters or fewer.".into());
        }
        if !AVATARS.contains(&self.avatar.as_str()) {
            return Err("Unknown avatar.".into());
        }
        if self.hue > 360 {
            return Err("Hue must be 0-360.".into());
        }
        if !RANKS.contains(&self.rank.as_str()) {
            return Err("Unknown rank.".into());
        }
        if !REGIONS.contains(&self.region.as_str()) {
            return Err("Unknown region.".into());
        }
        if !PLAYSTYLES.contains(&self.playstyle.as_str()) {
            return Err("Unknown playstyle.".into());
        }
        if self.games.is_empty() {
            return Err("Pick at least one game.".into());
        }
        if self.games.len() > MAX_GAMES {
            return Err(format!("Pick at most {MAX_GAMES} games."));
        }
        let mut seen = std::collections::HashSet::new();
        if !self.games.iter().all(|g| seen.insert(*g)) {
            return Err("A game is listed twice.".into());
        }
        // Steam app ids are small positive numbers; this also keeps them within the database's integer range.
        if self.games.iter().any(|g| *g == 0 || *g > i32::MAX as u32) {
            return Err("Unknown game.".into());
        }
        if self.looking_for.len() > MAX_LOOKING_FOR {
            return Err(format!(
                "Pick at most {MAX_LOOKING_FOR} things you're looking for."
            ));
        }
        if !self
            .looking_for
            .iter()
            .all(|t| LOOKING_FOR.contains(&t.as_str()))
        {
            return Err("Unknown \"looking for\" option.".into());
        }
        let mut seen = std::collections::HashSet::new();
        if !self.looking_for.iter().all(|t| seen.insert(t)) {
            return Err("A \"looking for\" option is listed twice.".into());
        }
        if !self
            .play_times
            .iter()
            .all(|t| PLAY_TIMES.iter().any(|(k, _)| k == t))
        {
            return Err("Unknown play time.".into());
        }
        let mut seen = std::collections::HashSet::new();
        if !self.play_times.iter().all(|t| seen.insert(t)) {
            return Err("A play time is listed twice.".into());
        }
        if !(MIN_UTC_OFFSET..=MAX_UTC_OFFSET).contains(&self.utc_offset_minutes) {
            return Err("That timezone is not valid.".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DevLoginRequest {
    pub username: String,
}

/// Which sign-in methods this server offers (GET /auth/config).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AuthConfig {
    pub discord: bool,
    /// Development-only username login.
    pub dev: bool,
}

/// The browser trades the one-time code from the Discord redirect for a session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExchangeRequest {
    pub code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthResponse {
    pub token: String,
    pub user: User,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Me {
    pub user: User,
    pub profile: Option<Profile>,
    pub adult_confirmed: bool,
    /// Present when the account was created through Discord.
    pub discord: Option<DiscordInfo>,
    /// Can open the moderation dashboard. Defaults to false so an older server still parses.
    #[serde(default)]
    pub is_moderator: bool,
}

/// What we know from Discord about a signed-in person.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiscordInfo {
    pub display_name: String,
    pub avatar_url: String,
}

/// A candidate on the swipe deck, with the reasons it was suggested.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DiscoverCard {
    pub profile: Profile,
    /// Names of the games you both play.
    pub shared_games: Vec<String>,
    /// They joined through your invite link (or you through theirs).
    #[serde(default)]
    pub is_friend: bool,
    /// Discord servers you are both in. Only filled in when both of you opted in to sharing.
    #[serde(default)]
    pub shared_servers: Vec<String>,
    pub same_region: bool,
    /// Steps between the two ranks; None if either player is Unranked.
    pub rank_gap: Option<u8>,
    /// "Looking for" tags you both picked.
    #[serde(default)]
    pub shared_looking_for: Vec<String>,
    /// Hours per week you are both usually online (0 if either has not set play times).
    #[serde(default)]
    pub shared_play_hours: u32,
    pub score: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwipeRequest {
    pub target_id: Uuid,
    pub liked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MatchedWith {
    pub match_id: Uuid,
    pub profile: Profile,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SwipeResponse {
    /// Set when this like completed a mutual match.
    pub matched: Option<MatchedWith>,
}

// ───────── Friends (invite links) ─────────

/// The signed-in person's own invite link.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InviteInfo {
    pub code: String,
    /// The full shareable address, e.g. https://tomo.pages.dev/invite/ab12cd34ef
    pub url: String,
}

/// What a visitor sees before signing in: who invited them. Deliberately minimal.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InvitePreview {
    pub inviter_name: String,
    pub inviter_emoji: Option<String>,
    pub inviter_avatar_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AcceptInviteRequest {
    pub code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AcceptInviteResponse {
    pub friend_name: String,
    /// True if you were already friends (opening the link twice is harmless).
    pub already_friends: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Friend {
    pub profile: Profile,
    /// Unix milliseconds.
    pub since_ms: i64,
}

// ───────── Discord servers (opt-in) ─────────

/// Which of your Discord servers Tomo knows about, if you opted in.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ServersStatus {
    pub connected: bool,
    /// Names of the servers being shared (small communities only).
    pub servers: Vec<String>,
}

/// Another Tomo player who is in one or more of the same (opted-in) servers as you.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ServerPerson {
    pub profile: Profile,
    pub shared_servers: Vec<String>,
}

// ───────── Chat ─────────

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ChatMessage {
    pub id: i64,
    pub match_id: Uuid,
    pub sender_id: Uuid,
    pub body: String,
    /// Unix milliseconds.
    pub created_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MatchSummary {
    pub match_id: Uuid,
    pub profile: Profile,
    pub last_message: Option<ChatMessage>,
    /// Messages from them that you have not read yet.
    pub unread: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatHistory {
    /// Oldest first.
    pub messages: Vec<ChatMessage>,
    /// The id of the last message the other person has read ("seen").
    pub other_last_read: i64,
    pub has_more: bool,
}

/// Frames sent by the browser over the WebSocket.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMsg {
    /// Must be the first frame.
    Auth {
        token: String,
    },
    Send {
        match_id: Uuid,
        body: String,
    },
    Typing {
        match_id: Uuid,
        typing: bool,
    },
    /// I have read everything up to and including this message id.
    Read {
        match_id: Uuid,
        up_to: i64,
    },
}

/// Frames sent by the server over the WebSocket.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMsg {
    Ready {
        user_id: Uuid,
    },
    Message {
        message: ChatMessage,
    },
    Typing {
        match_id: Uuid,
        user_id: Uuid,
        typing: bool,
    },
    Read {
        match_id: Uuid,
        user_id: Uuid,
        up_to: i64,
    },
    Error {
        message: String,
    },
    Unauthorized,
}

// ───────── Safety ─────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlockRequest {
    pub user_id: Uuid,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportRequest {
    pub user_id: Uuid,
    pub reason: String,
    pub details: String,
    pub also_block: bool,
}

// ───────── Moderation ─────────

/// The states a report can be in. Open reports are waiting for a moderator.
pub const REPORT_STATUSES: [&str; 3] = ["open", "dismissed", "actioned"];
/// Longest note a moderator can leave when closing a report or banning someone.
pub const MAX_MOD_NOTE: usize = 500;

/// Readable label for a report reason key ("spam" -> "Spam or scam").
pub fn report_reason_label(key: &str) -> &str {
    REPORT_REASONS
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, label)| *label)
        .unwrap_or(key)
}

/// A player as a moderator sees them: account name plus profile basics, if they made one.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModUser {
    pub user_id: Uuid,
    pub username: String,
    pub display_name: Option<String>,
    pub avatar: Option<String>,
    pub avatar_url: Option<String>,
    pub hue: u16,
    pub banned: bool,
    pub ban_reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModReport {
    pub id: Uuid,
    pub reporter: ModUser,
    pub reported: ModUser,
    pub reason: String,
    pub details: String,
    pub status: String,
    /// Unix milliseconds.
    pub created_at_ms: i64,
    pub resolved_at_ms: Option<i64>,
    pub resolution_note: String,
    /// Open reports against the same player, this one included.
    pub open_against: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModReportDetail {
    pub report: ModReport,
    /// The reporter's chat with the reported player, oldest first. Empty if they never matched.
    pub conversation: Vec<ChatMessage>,
    /// Every other report against the same player, newest first.
    pub other_reports: Vec<ModReport>,
}

/// What a moderator does with a report.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModAction {
    /// Nothing wrong: close the report.
    Dismiss,
    /// Dealt with outside Tomo (for example a warning): close it as actioned.
    Resolve,
    /// Ban the reported player and close every open report against them.
    Ban,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolveReportRequest {
    pub action: ModAction,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ErrorBody {
    pub error: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_reasons_have_labels() {
        assert_eq!(report_reason_label("spam"), "Spam or scam");
        assert_eq!(report_reason_label("made-up"), "made-up");
    }

    #[test]
    fn mod_actions_use_snake_case_on_the_wire() {
        let json = serde_json::to_string(&ModAction::Ban).unwrap();
        assert_eq!(json, "\"ban\"");
        let back: ModAction = serde_json::from_str("\"dismiss\"").unwrap();
        assert_eq!(back, ModAction::Dismiss);
    }

    #[test]
    fn me_without_is_moderator_still_parses() {
        let json = r#"{"user":{"id":"00000000-0000-0000-0000-000000000000","username":"a"},
                       "profile":null,"adult_confirmed":true,"discord":null}"#;
        let me: Me = serde_json::from_str(json).unwrap();
        assert!(!me.is_moderator);
    }

    fn valid() -> ProfileInput {
        ProfileInput {
            display_name: "Kitsune".into(),
            bio: "hi".into(),
            avatar: "🦊".into(),
            hue: 10,
            games: vec![730],
            rank: "Gold".into(),
            region: "SEA".into(),
            playstyle: "Chill".into(),
            mic: true,
            adult_confirmed: true,
            use_discord_avatar: false,
            looking_for: vec!["Duo partner".into()],
            play_times: vec!["weekday_evening".into()],
            utc_offset_minutes: 330,
        }
    }

    fn times(keys: &[&str]) -> Vec<String> {
        keys.iter().map(|k| k.to_string()).collect()
    }

    #[test]
    fn looking_for_and_play_times_are_checked() {
        assert!(valid().validate().is_ok());
        let mut p = valid();
        p.looking_for = vec!["World domination".into()];
        assert!(p.validate().is_err());
        let mut p = valid();
        p.looking_for = LOOKING_FOR[..5].iter().map(|s| s.to_string()).collect();
        assert!(p.validate().is_err(), "more than MAX_LOOKING_FOR");
        let mut p = valid();
        p.looking_for = vec!["Coaching".into(), "Coaching".into()];
        assert!(p.validate().is_err());
        let mut p = valid();
        p.play_times = times(&["weekday_brunch"]);
        assert!(p.validate().is_err());
        let mut p = valid();
        p.utc_offset_minutes = 900;
        assert!(p.validate().is_err());
    }

    #[test]
    fn a_play_time_is_six_hours_on_each_of_its_days() {
        let weekday = play_slots_utc(&times(&["weekday_evening"]), 0);
        assert_eq!(weekday.iter().map(|b| b.count_ones()).sum::<u32>(), 5 * 12);
        let weekend = play_slots_utc(&times(&["weekend_morning"]), 0);
        assert_eq!(weekend.iter().map(|b| b.count_ones()).sum::<u32>(), 2 * 12);
    }

    #[test]
    fn same_times_in_the_same_timezone_fully_overlap() {
        let t = times(&["weekday_evening", "weekend_afternoon"]);
        assert_eq!(shared_play_hours(&t, 330, &t, 330), 5 * 6 + 2 * 6);
    }

    #[test]
    fn overlap_is_worked_out_across_timezones() {
        // India 18:00-24:00 is 12:30-18:30 UTC. London (UTC+0) afternoons are 12:00-18:00 UTC,
        // so they share 5.5 hours a day, 27.5 a week, rounded down to 27.
        let india = times(&["weekday_evening"]);
        let london = times(&["weekday_afternoon"]);
        assert_eq!(shared_play_hours(&india, 330, &london, 0), 27);
        // The same local labels five and a half hours apart only share half an hour a day.
        assert_eq!(shared_play_hours(&india, 330, &india, 0), 2);
    }

    #[test]
    fn late_nights_wrap_across_the_week() {
        // Monday 00:00-06:00 in UTC+5:30 starts on Sunday evening UTC. It must not fall off the week.
        let t = times(&["weekday_late"]);
        let slots = play_slots_utc(&t, 330);
        assert_eq!(slots.iter().map(|b| b.count_ones()).sum::<u32>(), 5 * 12);
        assert_eq!(shared_play_hours(&t, 330, &t, 330), 30);
    }

    #[test]
    fn nothing_set_means_no_overlap() {
        assert_eq!(
            shared_play_hours(&[], 0, &times(&["weekday_evening"]), 0),
            0
        );
    }

    #[test]
    fn old_profiles_without_the_new_fields_still_parse() {
        let json = r#"{"user_id":"00000000-0000-0000-0000-000000000000","display_name":"a","bio":"",
            "avatar":"🦊","hue":0,"games":[],"rank":"Gold","region":"SEA","playstyle":"Chill","mic":true}"#;
        let p: Profile = serde_json::from_str(json).unwrap();
        assert!(p.looking_for.is_empty() && p.play_times.is_empty());
        assert_eq!(p.utc_offset_minutes, 0);
    }

    #[test]
    fn accepts_valid_profile() {
        assert!(valid().validate().is_ok());
    }

    #[test]
    fn rejects_bad_values() {
        let mut p = valid();
        p.display_name = "   ".into();
        assert!(p.validate().is_err());

        let mut p = valid();
        p.games = vec![];
        assert!(p.validate().is_err());

        let mut p = valid();
        p.rank = "Mythic".into();
        assert!(p.validate().is_err());

        let mut p = valid();
        p.bio = "x".repeat(281);
        assert!(p.validate().is_err());
    }

    #[test]
    fn game_lists_are_checked() {
        let mut p = valid();
        p.games = vec![730, 570, 1172470];
        assert!(p.validate().is_ok());

        p.games = vec![730, 730];
        assert!(p.validate().is_err(), "duplicates");

        p.games = vec![0];
        assert!(p.validate().is_err(), "app id 0 does not exist");

        p.games = vec![u32::MAX];
        assert!(p.validate().is_err(), "too big for the database");

        p.games = (1..=MAX_GAMES as u32).collect();
        assert!(p.validate().is_ok(), "exactly the maximum is fine");
        p.games.push(9999);
        assert!(p.validate().is_err(), "one over the maximum");
    }

    #[test]
    fn games_outside_steam_are_recognised_by_their_id() {
        let steam = Game {
            app_id: 730,
            name: "Counter-Strike 2".into(),
            banner: None,
        };
        let other = Game {
            app_id: OTHER_GAME_BASE + 1,
            name: "Valorant".into(),
            banner: None,
        };
        assert!(!steam.is_other());
        assert!(other.is_other());
    }

    #[test]
    fn classic_banner_address_when_steam_gave_no_path() {
        let g = Game {
            app_id: 730,
            name: "Counter-Strike 2".into(),
            banner: None,
        };
        assert_eq!(
            g.banner_url(),
            "https://cdn.cloudflare.steamstatic.com/steam/apps/730/header.jpg"
        );
    }

    #[test]
    fn hashed_banner_address_when_steam_gave_one() {
        let hash = "db8e0cf43c9475b96fb9446b4908de79fcb9f619";
        let g = Game {
            app_id: 4262460,
            name: "ROB RUN".into(),
            banner: Some(format!("{hash}/header.jpg")),
        };
        assert_eq!(
            g.banner_url(),
            format!("https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps/4262460/{hash}/header.jpg")
        );
    }

    #[test]
    fn only_the_exact_banner_shape_is_accepted() {
        let hash = "db8e0cf43c9475b96fb9446b4908de79fcb9f619";
        assert!(is_valid_banner_path("header.jpg"));
        assert!(is_valid_banner_path(&format!("{hash}/header.jpg")));
        for bad in [
            "",
            "../header.jpg",
            "header.png",
            "x/header.jpg",
            &format!("{hash}/other.jpg"),
            &format!("{hash}/header.jpg?x=1"),
            &format!("{}/header.jpg", hash.to_uppercase()),
            &format!("{hash}x/header.jpg"),
            &format!("{hash}/../header.jpg"),
            "//evil.example/header.jpg",
            &format!("https://evil.example/{hash}/header.jpg"),
            &format!("{hash}/header.jpg/extra"),
        ] {
            assert!(!is_valid_banner_path(bad), "{bad:?} must be rejected");
        }
    }

    #[test]
    fn a_hostile_banner_path_falls_back_to_the_classic_address() {
        let g = Game {
            app_id: 5,
            name: "x".into(),
            banner: Some("../../evil.jpg".into()),
        };
        assert_eq!(
            g.banner_url(),
            "https://cdn.cloudflare.steamstatic.com/steam/apps/5/header.jpg"
        );
    }
}
