//! mjai-compliant bot that only goes for tile efficiency
//! Very inefficient because it does a brute-force search.
use std::io::BufRead;

// Timeout set by mjai.app
const TIMEOUT: std::time::Duration = std::time::Duration::from_millis(2500);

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
    pub event: riichi::mjai::Event,
    pub meta: Metadata,
}

/// Convert our own weights into something similar to Mortal's
/// This allows for a prettier display in akagi
fn recommend_to_meta(weights: Vec<(u8, f32)>) -> Metadata {
    let mut weights = weights.clone();
    weights.sort_by_key(|&(x, _)| x);

    let mut mask_bits: u64 = 0;
    let mut q_values = vec![];
    for &(action, weight) in &weights {
        if (mask_bits & (1u64 << action)) == 1 {
            continue;
        }
        mask_bits |= 1u64 << action;
        q_values.push(weight);
    }

    Metadata {
        q_values: Some(q_values),
        mask_bits: Some(mask_bits),
        shanten: None,
        eval_time_ns: None,
    }
}


/// Shared implementation for single_player_tables and single_player_tables_simple
fn single_player_tables_inner(
    state: &riichi::state::PlayerState,
    simple: bool,
) -> Option<Vec<riichi::algo::sp::Candidate>> {
    let shanten = state.real_time_shanten();
    if state.tiles_left < 4 {
        return None;
    }
    if shanten == -1 {
        return Some(single_player_tables_after_discards(state));
    }

    let mut can_discard = state.last_cans.can_discard;
    let (tsumos_left, calc_haitei) = if can_discard {
        (state.tiles_left / 4, state.tiles_left % 4 == 0)
    } else {
        let target = state.rel(state.last_cans.target_actor) as u8;
        let tiles_left_at_next_tsumo = state.tiles_left.saturating_sub(4 - target);
        (
            tiles_left_at_next_tsumo / 4,
            tiles_left_at_next_tsumo % 4 == 0,
        )
    };
    if tsumos_left < 1 {
        return None;
    }

    let num_doras_in_fuuro = if state.is_menzen && state.ankan_overview[0].is_empty() {
        0
    } else {
        let num_doras_in_tehai: u8 = state
            .dora_indicators
            .iter()
            .map(|ind| state.tehai[ind.next().as_usize()])
            .sum();
        let num_akas = state.akas_in_hand.iter().filter(|&&b| b).count() as u8;
        state.doras_owned[0] - num_doras_in_tehai - num_akas
    };
    let calc_double_riichi = can_discard && state.can_w_riichi;

    let mut tehai = state.tehai;
    let mut akas_in_hand = state.akas_in_hand;
    let is_discard_after_riichi = can_discard && state.riichi_accepted[0];
    if is_discard_after_riichi {
        let last_tsumo = state.last_self_tsumo?;
        tehai[last_tsumo.deaka().as_usize()] -= 1;
        match last_tsumo.as_u8() {
            riichi::tu8!(5mr) => akas_in_hand[0] = false,
            riichi::tu8!(5pr) => akas_in_hand[1] = false,
            riichi::tu8!(5sr) => akas_in_hand[2] = false,
            _ => (),
        }
        can_discard = false;
    }

    let init_state = riichi::algo::sp::InitState {
        tehai,
        akas_in_hand,
        tiles_seen: state.tiles_seen,
        akas_seen: state.akas_seen,
    };
    let sp_calc = riichi::algo::sp::SPCalculator {
        tehai_len_div3: state.tehai_len_div3,
        is_menzen: state.is_menzen,
        chis: &state.chis,
        pons: &state.pons,
        minkans: &state.minkans,
        ankans: &state.ankans,
        bakaze: state.bakaze.as_u8(),
        jikaze: state.jikaze.as_u8(),
        num_doras_in_fuuro,
        prefer_riichi: state.riichi_declared[0] || state.last_cans.can_riichi || shanten != 0,
        dora_indicators: &state.dora_indicators,
        calc_double_riichi,
        calc_haitei,
        sort_result: true,
        maximize_win_prob: false,
        calc_tegawari: true,
        calc_shanten_down: true,
    };

    let mut max_ev_table = if simple {
        sp_calc.calc_simple(init_state, can_discard, tsumos_left, shanten).ok()?
    } else {
        sp_calc.calc(init_state, can_discard, tsumos_left, shanten).ok()?
    };

    if is_discard_after_riichi {
        max_ev_table[0].tile = state.last_self_tsumo?;
    }

    Some(max_ev_table)
}


/// Calculate the expected value of a hand assuming tsumo-only
pub fn single_player_tables(
    state: &riichi::state::PlayerState,
) -> Option<Vec<riichi::algo::sp::Candidate>> {
    single_player_tables_inner(state, false)
}

/// Calculate the future shanten and ukeira of a hand
pub fn single_player_tables_simple(
    state: &riichi::state::PlayerState,
) -> Option<Vec<riichi::algo::sp::Candidate>> {
    single_player_tables_inner(state, true)
}

/// Calculate the expected value of a hand with timeout fallback to simple calculation
pub fn single_player_tables_with_timeout(
    state: &riichi::state::PlayerState,
) -> Option<Vec<riichi::algo::sp::Candidate>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let state_clone = state.clone(); // requires Clone on PlayerState
    std::thread::spawn(move || {
        let result = single_player_tables(&state_clone);
        let _ = tx.send(result);
    });

    match rx.recv_timeout(TIMEOUT) {
        Ok(res) => res,
        Err(_) => single_player_tables_simple(state),
    }
}


/// Calculate the expected value of a hand even if the hand is already agari
pub fn single_player_tables_after_discards(
    state: &riichi::state::PlayerState,
) -> Vec<riichi::algo::sp::Candidate> {
    let mut candidates = vec![];
    for (tile, _) in state
        .discard_candidates_aka()
        .iter()
        .enumerate()
        .filter(|(_, c)| **c)
    {
        let tile = riichi::must_tile!(tile);
        let event = riichi::mjai::Event::Dahai {
            actor: state.player_id,
            pai: tile,
            tsumogiri: Some(tile) == state.last_self_tsumo,
        };
        let mut state = state.clone();
        state.update(&event).unwrap();
        if let Some(candidate) = &single_player_tables(&state).unwrap_or_default().first() {
            candidates.push(riichi::algo::sp::Candidate {
                tile,
                tenpai_probs: candidate.tenpai_probs,
                win_probs: candidate.win_probs,
                exp_values: candidate.exp_values,
                required_tiles: candidate.required_tiles,
                num_required_tiles: candidate.num_required_tiles,
                shanten_down: candidate.shanten_down,
            });
        }
    }

    candidates
}

/// Calculate the expected value of a hand after performing other non-dahai actions
pub fn single_player_tables_after_calls(
    state: &riichi::state::PlayerState,
) -> Vec<(
    Option<(riichi::mjai::Event, u8)>,
    Vec<riichi::algo::sp::Candidate>,
)> {
    use rayon::prelude::*;

    let mut events: Vec<Option<(riichi::mjai::Event, u8)>> = vec![];

    events.push(None);
    if state.last_cans.can_riichi {
        events.push(Some((
            riichi::mjai::Event::Reach {
                actor: state.player_id,
            },
            37,
        )));
    }
    if state.last_cans.can_chi_low {
        let pai = state.last_kawa_tile.unwrap();
        let first = pai.next();
        let can_akaize_consumed = match pai.as_u8() {
            riichi::tu8!(3m) | riichi::tu8!(4m) => state.akas_in_hand[0],
            riichi::tu8!(3p) | riichi::tu8!(4p) => state.akas_in_hand[1],
            riichi::tu8!(3s) | riichi::tu8!(4s) => state.akas_in_hand[2],
            _ => false,
        };
        let consumed = if can_akaize_consumed {
            [first.akaize(), first.next().akaize()]
        } else {
            [first, first.next()]
        };
        events.push(Some((
            riichi::mjai::Event::Chi {
                actor: state.player_id,
                target: state.last_cans.target_actor,
                pai,
                consumed,
            },
            38,
        )));
    }
    if state.last_cans.can_chi_mid {
        let pai = state.last_kawa_tile.unwrap();
        let can_akaize_consumed = match pai.as_u8() {
            riichi::tu8!(4m) | riichi::tu8!(6m) => state.akas_in_hand[0],
            riichi::tu8!(4p) | riichi::tu8!(6p) => state.akas_in_hand[1],
            riichi::tu8!(4s) | riichi::tu8!(6s) => state.akas_in_hand[2],
            _ => false,
        };
        let consumed = if can_akaize_consumed {
            [pai.prev().akaize(), pai.next().akaize()]
        } else {
            [pai.prev(), pai.next()]
        };
        events.push(Some((
            riichi::mjai::Event::Chi {
                actor: state.player_id,
                target: state.last_cans.target_actor,
                pai,
                consumed,
            },
            39,
        )));
    }
    if state.last_cans.can_chi_high {
        let pai = state.last_kawa_tile.unwrap();
        let last = pai.prev();
        let can_akaize_consumed = match pai.as_u8() {
            riichi::tu8!(6m) | riichi::tu8!(7m) => state.akas_in_hand[0],
            riichi::tu8!(6p) | riichi::tu8!(7p) => state.akas_in_hand[1],
            riichi::tu8!(6s) | riichi::tu8!(7s) => state.akas_in_hand[2],
            _ => false,
        };
        let consumed = if can_akaize_consumed {
            [last.prev().akaize(), last.akaize()]
        } else {
            [last.prev(), last]
        };
        events.push(Some((
            riichi::mjai::Event::Chi {
                actor: state.player_id,
                target: state.last_cans.target_actor,
                pai,
                consumed,
            },
            40,
        )));
    }
    if state.last_cans.can_pon {
        let pai = state.last_kawa_tile.unwrap();
        let can_akaize_consumed = match pai.as_u8() {
            riichi::tu8!(5m) => state.akas_in_hand[0],
            riichi::tu8!(5p) => state.akas_in_hand[1],
            riichi::tu8!(5s) => state.akas_in_hand[2],
            _ => false,
        };
        let consumed = if can_akaize_consumed {
            [pai.akaize(), pai.deaka()]
        } else {
            [pai.deaka(); 2]
        };
        events.push(Some((
            riichi::mjai::Event::Pon {
                actor: state.player_id,
                target: state.last_cans.target_actor,
                pai,
                consumed,
            },
            41,
        )));
    }
    if state.last_cans.can_daiminkan {
        let tile = state.last_kawa_tile.unwrap();
        let consumed = if tile.is_aka() {
            [tile.deaka(); 3]
        } else {
            [tile.akaize(), tile, tile]
        };
        events.push(Some((
            riichi::mjai::Event::Daiminkan {
                actor: state.player_id,
                target: state.last_cans.target_actor,
                pai: tile,
                consumed,
            },
            42,
        )));
    }
    if state.last_cans.can_ankan {
        for tile in &state.ankan_candidates {
            events.push(Some((
                riichi::mjai::Event::Ankan {
                    actor: state.player_id,
                    consumed: [tile.akaize(), *tile, *tile, *tile],
                },
                42,
            )));
        }
    }
    if state.last_cans.can_kakan {
        for tile in &state.kakan_candidates {
            let can_akaize_target = match tile.as_u8() {
                riichi::tu8!(5m) => state.akas_in_hand[0],
                riichi::tu8!(5p) => state.akas_in_hand[1],
                riichi::tu8!(5s) => state.akas_in_hand[2],
                _ => false,
            };
            let (pai, consumed) = if can_akaize_target {
                (tile.akaize(), [tile.deaka(); 3])
            } else {
                (tile.deaka(), [tile.akaize(), tile.deaka(), tile.deaka()])
            };
            events.push(Some((
                riichi::mjai::Event::Kakan {
                    actor: state.player_id,
                    pai,
                    consumed,
                },
                42,
            )));
        }
    }

    events
        .into_par_iter()
        .map(|event| {
            let mut state = state.clone();
            if let Some((ref event, _)) = event {
                state.update(event).unwrap();
            } else if state.last_cans.can_riichi {
                // if can_riichi then no action is equivalent to an explicit deny of riichi
                state.last_cans.can_riichi = false;
            }
            let tables = single_player_tables_with_timeout(&state).unwrap_or_default();
            (event, tables)
        })
        .collect()
}

/// Calculate the expected value for every possible action
pub fn single_player_tables_values(
    state: &riichi::state::PlayerState,
) -> Vec<((riichi::mjai::Event, u8), f32)> {
    let mut weights = vec![];
    for (event, candidates) in single_player_tables_after_calls(state) {
        if let Some((event, mask_bit)) = event {
            // the aftermath of an event call (chi, pon, kan, riichi)
            let called_tile = match event {
                riichi::mjai::Event::Chi { pai, .. } | riichi::mjai::Event::Pon { pai, .. } => {
                    Some(pai.deaka())
                }
                _ => None,
            };
            let Some(candidate) = candidates
                .iter()
                .find(|candidate| Some(candidate.tile.deaka()) != called_tile)
            else {
                continue;
            };
            let exp_value = candidate.exp_values.first().cloned().unwrap_or_default();
            let win_prob = candidate.win_probs.first().cloned().unwrap_or_default();
            let tenpai_prob = candidate.tenpai_probs.first().cloned().unwrap_or_default();
            // don't let the bot riichi just for the sake of riichi but encourage it to kan, represented by arbitrary 1000 points at agari
            let score_bonus = match event {
                riichi::mjai::Event::Reach { .. } => -1000.0 * win_prob,
                riichi::mjai::Event::Daiminkan { .. }
                | riichi::mjai::Event::Ankan { .. }
                | riichi::mjai::Event::Kakan { .. } => 1000.0 * win_prob,
                _ => 0.0,
            };
            // weigh based on expected value or win/tenpai chance
            weights.push((
                (event, mask_bit),
                if exp_value > 0.0 {
                    exp_value + score_bonus
                } else if win_prob > 0.0 {
                    -1000.0 * (1.0 - win_prob) + score_bonus
                } else {
                    -1000.0 - -1000.0 * (1.0 - tenpai_prob) + score_bonus
                },
            ))
        } else if candidates.len() == 1 && candidates[0].tile == riichi::t!(?) {
            // pass
            for candidate in candidates {
                let exp_value = candidate.exp_values.first().cloned().unwrap_or_default();
                let win_prob = candidate.win_probs.first().cloned().unwrap_or_default();
                let tenpai_prob = candidate.tenpai_probs.first().cloned().unwrap_or_default();
                weights.push((
                    (riichi::mjai::Event::None, 45),
                    if exp_value > 0.0 {
                        exp_value
                    } else if win_prob > 0.0 {
                        -1000.0 * (1.0 - win_prob)
                    } else {
                        -1000.0 - -1000.0 * (1.0 - tenpai_prob)
                    },
                ))
            }
        } else if !candidates.is_empty() {
            // dahai candidates
            let rule_discard_candidates = state.discard_candidates_aka();
            for candidate in candidates {
                if !rule_discard_candidates[candidate.tile.as_usize()] {
                    continue;
                }
                let event = riichi::mjai::Event::Dahai {
                    actor: state.player_id,
                    pai: candidate.tile,
                    tsumogiri: Some(candidate.tile) == state.last_self_tsumo,
                };
                let exp_value = candidate.exp_values.first().cloned().unwrap_or_default();
                let win_prob = candidate.win_probs.first().cloned().unwrap_or_default();
                let tenpai_prob = candidate.tenpai_probs.first().cloned().unwrap_or_default();
                weights.push((
                    (event, candidate.tile.as_u8()),
                    if exp_value > 0.0 {
                        exp_value
                    } else if win_prob > 0.0 {
                        -1000.0 * (1.0 - win_prob)
                    } else {
                        -1000.0 - -1000.0 * (1.0 - tenpai_prob)
                    },
                ))
            }
        } else if state.last_cans.can_discard {
            // failed evaluation when our turn (no more tsumos) -> improve shanten
            let discard_candidates = state.discard_candidates_aka();
            let tile = (0..37)
                .filter(|tile| discard_candidates[*tile])
                .map(|tile| riichi::must_tile!(tile))
                .max_by_key(|tile| {
                    (
                        state.next_shanten_discards[tile.deaka().as_usize()],
                        state.keep_shanten_discards[tile.deaka().as_usize()],
                        !tile.is_aka(),
                        state.last_self_tsumo == Some(*tile),
                    )
                })
                .unwrap();
            let event = riichi::mjai::Event::Dahai {
                actor: state.player_id,
                pai: tile,
                tsumogiri: Some(tile) == state.last_self_tsumo,
            };
            weights.push(((event, tile.as_u8()), 0.0))
        } else {
            // failed evaluation for no action when not our turn -> pass
            weights.push(((riichi::mjai::Event::None, 45), 0.0));
        }
    }

    weights.sort_by(|(_, a), (_, b)| b.partial_cmp(a).unwrap());

    weights
}

/// Decide the best action based on the expected value
pub fn decide_best_action(state: &riichi::state::PlayerState) -> EventExt {
    let weights = single_player_tables_values(state);
    let recommend = weights
        .iter()
        .map(|((_, bit), value)| (*bit, *value))
        .collect::<Vec<_>>();
    EventExt {
        event: weights[0].0.0.clone(),
        meta: recommend_to_meta(recommend),
    }
}


pub fn main() {
    let player_id: u8 = std::env::args().nth(1).unwrap().parse().unwrap();
    // let player_id: u8 = 0;
    let mut state = riichi::state::PlayerState::new(player_id);
    // let file = std::fs::File::open("example.json").unwrap();
    // let reader = std::io::BufReader::new(file);
    // for line in reader.lines() {
    for line in std::io::stdin().lock().lines() {
        let line = line.unwrap();
        let events: Vec<riichi::mjai::Event> = if line.trim_start().starts_with('{') {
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
            // if the best-case ura-dora will not end the game with us in 4th place
            EventExt {
                event: riichi::mjai::Event::Hora {
                    actor: state.player_id,
                    target: state.last_cans.target_actor,
                    deltas: None,
                    ura_markers: None,
                },
                meta: recommend_to_meta(vec![(43, 1.0), (45, 0.0)]),
            }
        } else if state.rule_based_ryukyoku() {
            // if we have exactly 9 unique orphans and less than 7 are honors
            EventExt {
                event: riichi::mjai::Event::Ryukyoku { deltas: None },
                meta: recommend_to_meta(vec![(44, 1.0), (45, 0.0)]),
            }
        } else if state.last_cans.can_discard && state.riichi_accepted[0] {
            EventExt {
                event: riichi::mjai::Event::Dahai {
                    actor: state.player_id,
                    pai: state.last_self_tsumo.unwrap(),
                    tsumogiri: true,
                },
                meta: recommend_to_meta(vec![(state.last_self_tsumo.unwrap().as_u8(), 0.0)]),
            }
        } else if state.last_cans.can_act() {
            decide_best_action(&state)
        } else {
            EventExt {
                event: riichi::mjai::Event::None,
                meta: recommend_to_meta(vec![]),
            }
        };
        event.meta.eval_time_ns = Some(eval_time_start.elapsed().as_nanos() as u64);
        event.meta.shanten = Some(state.real_time_shanten());
        eprintln!("-> {}", serde_json::to_string(&event).unwrap());
        println!("{}", serde_json::to_string(&event).unwrap());
    }
}
