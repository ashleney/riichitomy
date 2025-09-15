//! mjai-compliant bot that only goes for tile efficiency
//! Very inefficient because it does a brute-force search.
use clap::Parser;
use riichi::hand::tiles_to_string;
use std::io::BufRead;

use riichi::algo::agari::yaku::{YakuLanguage, localize_yaku};
use riichi::algo::sp::SPOptions;
use riichi::chi_type::ChiType;
use riichi::mjai::Event;
use riichi::state::PlayerState;

// Timeout set by mjai.app
const TIMEOUT: std::time::Duration = std::time::Duration::from_millis(2000);

/// Custom metadata that mimics mortal's
#[serde_with::skip_serializing_none]
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Metadata {
    /// This is named q-values but actually it's just the preference of the bot
    /// Included purely for compatibility with akagi
    pub q_values: Option<Vec<f32>>,
    pub mask_bits: Option<u64>,
    pub shanten: Option<i8>,
    pub eval_time_ns: Option<u64>,
}

/// Basic mjai event with some potential extra data
#[serde_with::skip_serializing_none]
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct EventExt {
    #[serde(flatten)]
    pub event: Event,
    pub meta: Metadata,
}

fn event_to_mask(event: &Event) -> u8 {
    match event {
        Event::Dahai { pai, .. } => pai.as_u8(),
        Event::Reach { .. } => 37,
        Event::Chi { pai, consumed, .. } => match ChiType::new(*consumed, *pai) {
            ChiType::Low => 38,
            ChiType::Mid => 39,
            ChiType::High => 40,
        },
        Event::Pon { .. } => 41,
        Event::Daiminkan { .. } | Event::Kakan { .. } | Event::Ankan { .. } => 42,
        Event::Hora { .. } => 43,
        Event::Ryukyoku { .. } => 44,
        Event::None => 45,
        _ => panic!("Invalid event for mask {event:?}"),
    }
}

/// Convert our own weights into something similar to Mortal's
/// This allows for a prettier display in akagi
impl Metadata {
    fn from_values(values: Vec<(Event, f32)>) -> Self {
        let mut values = values
            .iter()
            .map(|(event, weight)| (event_to_mask(event), *weight))
            .collect::<Vec<_>>();
        values.sort_by_key(|&(x, _)| x);

        let mut mask_bits: u64 = 0;
        let mut q_values = vec![];
        for &(action, weight) in &values {
            if (mask_bits & (1u64 << action)) == 1 {
                continue;
            }
            mask_bits |= 1u64 << action;
            q_values.push(weight);
        }

        Self {
            q_values: Some(q_values),
            mask_bits: Some(mask_bits),
            shanten: None,
            eval_time_ns: None,
        }
    }
}

impl EventExt {
    fn from_weights(weights: Vec<(Event, f32)>) -> Self {
        let event = weights.first().map(|(e, _)| e.clone()).unwrap_or(Event::None);
        Self {
            event,
            meta: Metadata::from_values(weights),
        }
    }

    fn from_event(event: Event) -> Self {
        Self {
            event: event.clone(),
            meta: Metadata::from_values(vec![(event, 1.), (Event::None, 0.)]),
        }
    }
}

/// Calculate the expected value for every possible action
fn single_player_tables_values(state: &PlayerState, options: &Options) -> Vec<(Event, f32)> {
    let sp_options = SPOptions {
        max_shanten: 3,
        calc_tegawari: Some(2),
        calc_shanten_down: Some(1),
        min_score: options.min_score,
        ..Default::default()
    };

    let (tx, rx) = std::sync::mpsc::channel();
    let state_clone = state.clone(); // requires Clone on PlayerState
    std::thread::spawn(move || {
        let result = state_clone.single_player_tables_for_events(&sp_options);
        let _ = tx.send(result);
    });
    let tables = match rx.recv_timeout(TIMEOUT) {
        Ok(res) => res,
        Err(_) => state.single_player_tables_for_events(&SPOptions {
            max_shanten: -1,
            ..Default::default()
        }),
    };

    // info prints
    eprintln!(
        "{} - {:?}",
        tiles_to_string(&state.tehai, state.akas_in_hand),
        state.fuuro_overview[0]
    );
    for (event, candidate) in &tables {
        let exp_value = candidate.exp_values.first().cloned().unwrap_or(0.0);
        let win_prob = candidate.win_probs.first().cloned().unwrap_or(0.0);
        let tenpai_prob = candidate.tenpai_probs.first().cloned().unwrap_or(0.0);
        let mut yaku_str = vec![];
        if let Some(yaku_probs) = candidate.yaku.first() {
            for (y, p) in yaku_probs.sorted_yaku() {
                yaku_str.push(format!(
                    "{} ({}%)",
                    localize_yaku(y, YakuLanguage::RomajiShort),
                    ((p / win_prob) * 100.0).round()
                ));
            }
            if candidate.yaku[0].dora > 0.0 {
                yaku_str.push(format!("Dora ({:.2})", candidate.yaku[0].dora / win_prob));
            }
            if candidate.yaku[0].aka_dora > 0.0 {
                yaku_str.push(format!("Akadora ({:.2})", candidate.yaku[0].aka_dora / win_prob));
            }
            if candidate.yaku[0].ura_dora > 0.0 {
                yaku_str.push(format!("Uradora ({:.2})", candidate.yaku[0].ura_dora / win_prob));
            }
        }
        eprintln!(
            "{:<3} {:>5} {:>6} {:>6.2}% {:>6.2}% {} {} {} {}",
            event.to_decision_string(),
            exp_value.round(),
            if win_prob > 0.0 { (exp_value / win_prob).round() } else { 0.0 },
            win_prob * 100.0,
            tenpai_prob * 100.0,
            if candidate.shanten_down { '-' } else { '+' },
            candidate.num_required_tiles,
            candidate
                .required_tiles
                .iter()
                .map(|r| format!("{}[{}]", r.tile, r.count))
                .collect::<Vec<_>>()
                .join(" "),
            yaku_str.join(" "),
        )
    }

    tables
        .into_iter()
        .map(|(event, candidate)| (event, candidate.exp_values.first().cloned().unwrap_or(0.0)))
        .collect::<Vec<_>>()
}

#[derive(Parser, Debug)]
struct Options {
    /// Player ID
    player_id: u8,
    /// Minimum score allowed
    #[arg(long)]
    min_score: Option<i32>,
    /// Return events like akochan
    #[arg(long)]
    akochan: bool,
}

impl Options {
    // allows akochan-like usage when invoked as `system.exe pipe <ignored> <player_id>`
    pub fn parse_as_akochan() -> Self {
        let mut argv: Vec<String> = std::env::args().collect();

        if argv.len() >= 4 && argv[1] == "pipe" {
            argv.splice(1..=2, ["--akochan".to_owned()]);
        }

        Self::parse_from(argv)
    }
}

pub fn main() {
    let options = Options::parse_as_akochan();
    let mut state = PlayerState::new(options.player_id);
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        let events: Vec<Event> = if line.trim_start().starts_with('{') {
            vec![serde_json::from_str(&line).unwrap()]
        } else {
            serde_json::from_str(&line).unwrap()
        };
        eprintln!("<- {}", serde_json::to_string(&events).unwrap());
        for event in events.iter() {
            state.update(event).unwrap();
        }
        let eval_time_start = std::time::Instant::now();
        let mut event = if state.rule_based_agari() {
            // agari iff the best-case ura-dora will not end the game with us in 4th place
            EventExt::from_event(Event::Hora {
                actor: state.player_id,
                target: state.last_cans.target_actor,
                deltas: None,
                ura_markers: None,
            })
        } else if state.rule_based_ryukyoku() {
            // ryukyoky iff we have exactly 9 unique orphans and less than 7 are honors
            EventExt::from_event(Event::Ryukyoku { deltas: None })
        } else if state.last_cans.can_discard && state.riichi_accepted[0] {
            EventExt::from_event(Event::Dahai {
                actor: state.player_id,
                pai: state.last_self_tsumo.unwrap(),
                tsumogiri: true,
            })
        } else if state.last_cans.can_act() {
            EventExt::from_weights(single_player_tables_values(&state, &options))
        } else {
            EventExt::from_weights(vec![])
        };
        event.meta.eval_time_ns = Some(eval_time_start.elapsed().as_nanos() as u64);
        event.meta.shanten = Some(state.real_time_shanten());
        eprintln!("-> {}", serde_json::to_string(&event).unwrap());
        if options.akochan {
            println!("{}", serde_json::to_string(&vec![event]).unwrap());
        } else {
            println!("{}", serde_json::to_string(&event).unwrap());
        }
    }
}
