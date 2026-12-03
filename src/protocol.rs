use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct PlayerRef {
    pub name: String,
    pub team_num: i64,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct PlayerState {
    pub name: String,
    pub team_num: i64,
    #[serde(rename = "bBoosting")]
    pub boosting: bool,
    #[serde(rename = "bSupersonic")]
    pub supersonic: bool,
    #[serde(rename = "bOnGround")]
    pub on_ground: bool,
    #[serde(rename = "bHasCar")]
    pub has_car: bool,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Team {
    pub team_num: i64,
    pub color_primary: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct GameState {
    pub teams: Vec<Team>,
    #[serde(rename = "bReplay")]
    pub replay: bool,
    #[serde(rename = "bHasTarget")]
    pub has_target: bool,
    pub target: Option<PlayerRef>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct UpdateState {
    pub players: Vec<PlayerState>,
    pub game: GameState,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Ball {
    pub pre_hit_speed: f32,
    pub post_hit_speed: f32,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct BallHit {
    pub players: Vec<PlayerRef>,
    pub ball: Ball,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Statfeed {
    pub event_name: String,
    pub main_target: Option<PlayerRef>,
    pub secondary_target: Option<PlayerRef>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct GoalScored {
    pub scorer: Option<PlayerRef>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct CrossbarHit {
    pub impact_force: f32,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct MatchEnded {
    pub winner_team_num: i64,
}

#[derive(Debug)]
pub enum Message {
    UpdateState(UpdateState),
    BallHit(BallHit),
    Statfeed(Statfeed),
    GoalScored(GoalScored),
    CrossbarHit(CrossbarHit),
    CountdownBegin,
    RoundStarted,
    GoalReplayStart,
    GoalReplayEnd,
    MatchEnded(MatchEnded),
    MatchDestroyed,
    Other,
}

#[derive(Deserialize)]
struct Envelope {
    #[serde(rename = "Event")]
    event: String,
    #[serde(rename = "Data", default)]
    data: Value,
}

fn payload<T: DeserializeOwned>(data: Value) -> Result<T, serde_json::Error> {
    match data {
        Value::String(inner) => serde_json::from_str(&inner),
        other => serde_json::from_value(other),
    }
}

pub fn parse(text: &str) -> Result<Message, serde_json::Error> {
    let envelope: Envelope = serde_json::from_str(text)?;
    Ok(match envelope.event.as_str() {
        "UpdateState" => Message::UpdateState(payload(envelope.data)?),
        "BallHit" => Message::BallHit(payload(envelope.data)?),
        "StatfeedEvent" => Message::Statfeed(payload(envelope.data)?),
        "GoalScored" => Message::GoalScored(payload(envelope.data)?),
        "CrossbarHit" => Message::CrossbarHit(payload(envelope.data)?),
        "CountdownBegin" => Message::CountdownBegin,
        "RoundStarted" => Message::RoundStarted,
        "GoalReplayStart" => Message::GoalReplayStart,
        "GoalReplayEnd" => Message::GoalReplayEnd,
        "MatchEnded" => Message::MatchEnded(payload(envelope.data)?),
        "MatchDestroyed" => Message::MatchDestroyed,
        _ => Message::Other,
    })
}
