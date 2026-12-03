use crate::protocol::{Message, PlayerRef, Team};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TeamColors {
    pub mine: [u8; 3],
    pub other: Option<[u8; 3]>,
}

fn parse_color(hex: &str) -> Option<[u8; 3]> {
    let channel = |index: usize| {
        hex.get(index..index + 2)
            .and_then(|part| u8::from_str_radix(part, 16).ok())
    };
    Some([channel(0)?, channel(2)?, channel(4)?])
}

fn team_colors(teams: &[Team], mine: i64) -> Option<TeamColors> {
    let color = |wanted: bool| {
        teams
            .iter()
            .find(|team| (team.team_num == mine) == wanted)
            .and_then(|team| parse_color(&team.color_primary))
    };
    Some(TeamColors {
        mine: color(true)?,
        other: color(false),
    })
}

#[derive(Debug, Clone, PartialEq)]
pub enum Trigger {
    Me(String),
    Team(Option<TeamColors>),
    Hit { delta: f32 },
    OtherHit { delta: f32 },
    Crossbar { force: f32 },
    Save,
    Demo,
    Demoed,
    GoalFor { mine: bool },
    GoalAgainst,
    Countdown,
    RoundStart,
    MatchEnd { won: bool },
    Land { air_ms: f32 },
    Jump { air: bool },
    Boost(bool),
    Supersonic(bool),
    Silence,
}

pub struct Tracker {
    me: Option<String>,
    forced: bool,
    team: Option<i64>,
    replay: bool,
    round_active: bool,
    boosting: bool,
    supersonic: bool,
    air_since: Option<u64>,
    car_live: bool,
    grounded: bool,
    countdown: bool,
    air_jump: bool,
    jumped_at: Option<u64>,
    colors: Option<TeamColors>,
}

const AIR_JUMP_WINDOW_MS: u64 = 1500;
const TAKEOFF_GRACE_MS: u64 = 200;

impl Tracker {
    pub fn new(player_name: Option<String>) -> Self {
        let me = player_name.filter(|name| !name.is_empty());
        Self {
            forced: me.is_some(),
            me,
            team: None,
            replay: false,
            round_active: false,
            boosting: false,
            supersonic: false,
            air_since: None,
            car_live: false,
            grounded: false,
            countdown: false,
            air_jump: false,
            jumped_at: None,
            colors: None,
        }
    }

    pub fn sustained(&self) -> bool {
        self.boosting || self.supersonic
    }

    pub fn jump(&mut self, now_ms: u64, out: &mut Vec<Trigger>) {
        if !self.car_live || self.countdown {
            return;
        }
        if self.grounded {
            self.grounded = false;
            self.air_jump = true;
            self.jumped_at = Some(now_ms);
            out.push(Trigger::Jump { air: false });
        } else if self.air_jump {
            let in_window = self
                .jumped_at
                .is_none_or(|at| now_ms.saturating_sub(at) <= AIR_JUMP_WINDOW_MS);
            if in_window {
                self.air_jump = false;
                out.push(Trigger::Jump { air: true });
            }
        }
    }

    pub fn reset(&mut self, out: &mut Vec<Trigger>) {
        self.team = None;
        self.replay = false;
        self.round_active = false;
        self.air_since = None;
        self.car_live = false;
        self.countdown = false;
        self.set_boosting(false, out);
        self.set_supersonic(false, out);
        if self.colors.take().is_some() {
            out.push(Trigger::Team(None));
        }
    }

    fn is_me(&self, player: Option<&PlayerRef>) -> bool {
        match (&self.me, player) {
            (Some(me), Some(player)) => !player.name.is_empty() && *me == player.name,
            _ => false,
        }
    }

    fn set_boosting(&mut self, boosting: bool, out: &mut Vec<Trigger>) {
        if self.boosting != boosting {
            self.boosting = boosting;
            out.push(Trigger::Boost(boosting));
        }
    }

    fn set_supersonic(&mut self, supersonic: bool, out: &mut Vec<Trigger>) {
        if self.supersonic != supersonic {
            self.supersonic = supersonic;
            out.push(Trigger::Supersonic(supersonic));
        }
    }

    fn set_replay(&mut self, replay: bool, out: &mut Vec<Trigger>) {
        if self.replay != replay {
            self.replay = replay;
            if replay {
                self.air_since = None;
                self.set_boosting(false, out);
                self.set_supersonic(false, out);
                out.push(Trigger::Silence);
            }
        }
    }

    pub fn handle(&mut self, message: Message, now_ms: u64, out: &mut Vec<Trigger>) {
        match message {
            Message::UpdateState(state) => {
                self.set_replay(state.game.replay, out);
                if !self.forced && !self.replay && state.game.has_target {
                    let target = state.game.target.filter(|target| !target.name.is_empty());
                    if let Some(target) = target {
                        let known = self.me.as_deref() == Some(target.name.as_str());
                        if !known && (self.me.is_none() || self.round_active) {
                            out.push(Trigger::Me(target.name.clone()));
                            self.me = Some(target.name);
                        }
                    }
                }
                let mine = self
                    .me
                    .as_deref()
                    .and_then(|me| state.players.iter().find(|player| player.name == me));
                let Some(player) = mine else {
                    self.air_since = None;
                    self.car_live = false;
                    self.set_boosting(false, out);
                    self.set_supersonic(false, out);
                    return;
                };
                self.team = Some(player.team_num);
                let live = !self.replay;
                let colors = team_colors(&state.game.teams, player.team_num);
                let (boosting, supersonic) = (player.boosting, player.supersonic);
                let (has_car, on_ground) = (player.has_car, player.on_ground);

                self.set_boosting(boosting && live, out);
                self.set_supersonic(supersonic && live, out);
                if colors.is_some() && colors != self.colors {
                    self.colors = colors;
                    out.push(Trigger::Team(colors));
                }
                self.car_live = live && has_car;
                let taking_off = self
                    .jumped_at
                    .is_some_and(|at| now_ms.saturating_sub(at) < TAKEOFF_GRACE_MS);
                if !taking_off {
                    self.grounded = on_ground;
                    if on_ground {
                        self.air_jump = true;
                        self.jumped_at = None;
                    }
                }
                if !live || !has_car {
                    self.air_since = None;
                } else if on_ground {
                    if let Some(since) = self.air_since.take() {
                        out.push(Trigger::Land {
                            air_ms: now_ms.saturating_sub(since) as f32,
                        });
                    }
                } else if self.air_since.is_none() {
                    self.air_since = Some(now_ms);
                }
            }
            Message::BallHit(hit) => {
                if self.replay || self.me.is_none() {
                    return;
                }
                let delta = (hit.ball.post_hit_speed - hit.ball.pre_hit_speed).abs();
                if hit.players.iter().any(|player| self.is_me(Some(player))) {
                    out.push(Trigger::Hit { delta });
                } else {
                    out.push(Trigger::OtherHit { delta });
                }
            }
            Message::Statfeed(feed) => {
                if self.replay {
                    return;
                }
                match feed.event_name.as_str() {
                    "Demolish" => {
                        if self.is_me(feed.main_target.as_ref()) {
                            out.push(Trigger::Demo);
                        }
                        if self.is_me(feed.secondary_target.as_ref()) {
                            out.push(Trigger::Demoed);
                        }
                    }
                    "Save" | "EpicSave" => {
                        if self.is_me(feed.main_target.as_ref()) {
                            out.push(Trigger::Save);
                        }
                    }
                    _ => {}
                }
            }
            Message::GoalScored(goal) => {
                let scorer = goal.scorer.filter(|scorer| !scorer.name.is_empty());
                if let (Some(scorer), Some(team)) = (scorer, self.team) {
                    self.round_active = false;
                    if scorer.team_num == team {
                        let mine = self.is_me(Some(&scorer));
                        out.push(Trigger::GoalFor { mine });
                    } else {
                        out.push(Trigger::GoalAgainst);
                    }
                }
            }
            Message::CrossbarHit(hit) => {
                if !self.replay {
                    out.push(Trigger::Crossbar {
                        force: hit.impact_force,
                    });
                }
            }
            Message::CountdownBegin => {
                self.air_since = None;
                self.countdown = true;
                self.set_replay(false, out);
                out.push(Trigger::Countdown);
            }
            Message::RoundStarted => {
                self.round_active = true;
                self.countdown = false;
                self.air_since = None;
                self.set_replay(false, out);
                out.push(Trigger::RoundStart);
            }
            Message::GoalReplayStart => self.set_replay(true, out),
            Message::GoalReplayEnd => self.set_replay(false, out),
            Message::MatchEnded(ended) => {
                self.round_active = false;
                if let Some(team) = self.team {
                    out.push(Trigger::MatchEnd {
                        won: ended.winner_team_num == team,
                    });
                }
            }
            Message::MatchDestroyed => self.reset(out),
            Message::Other => {}
        }
    }
}
