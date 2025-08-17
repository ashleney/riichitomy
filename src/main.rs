pub fn single_player_tables(
    state: &riichi::state::PlayerState,
    shanten: i8,
) -> Option<Vec<riichi::algo::sp::Candidate>> {
    if state.tiles_left < 4 {
        return None;
    }
    if shanten == -1 {
        return None;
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
        calc_shanten_down: shanten <= 4,
    };

    let mut max_ev_table = sp_calc
        .calc(init_state, can_discard, tsumos_left, shanten)
        .ok()?;
    max_ev_table.sort_by_key(|candidate| {
        if !candidate.exp_values.is_empty() {
            -((candidate.exp_values[0] * candidate.win_probs[0]).powi(2) / candidate.win_probs[0])
                as i32
        } else {
            0
        }
    });
    if is_discard_after_riichi {
        max_ev_table[0].tile = state.last_self_tsumo?;
    }

    Some(max_ev_table)
}

pub fn single_player_tables_after_calls(
    state: &riichi::state::PlayerState,
) -> Vec<(
    Option<riichi::mjai::Event>,
    Vec<riichi::algo::sp::Candidate>,
)> {
    let mut candidates = vec![];
    if state.last_cans.can_discard {
        if state.last_cans.can_riichi {
            candidates.push((
                Some(riichi::mjai::Event::Reach {
                    actor: state.player_id,
                }),
                single_player_tables(state, state.real_time_shanten()).unwrap_or_default(),
            ));
            let mut state = state.clone();
            state.last_cans.can_riichi = false;
            candidates.push((
                None,
                single_player_tables(&state, state.real_time_shanten()).unwrap_or_default(),
            ));
        } else {
            candidates.push((
                None,
                single_player_tables(state, state.real_time_shanten()).unwrap_or_default(),
            ));
        }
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
        let event = riichi::mjai::Event::Chi {
            actor: state.player_id,
            target: state.last_cans.target_actor,
            pai,
            consumed,
        };
        let mut state = state.clone();
        state.update(&event).unwrap();
        candidates.push((
            Some(event),
            single_player_tables(&state, state.real_time_shanten()).unwrap_or_default(),
        ));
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
        let event = riichi::mjai::Event::Chi {
            actor: state.player_id,
            target: state.last_cans.target_actor,
            pai,
            consumed,
        };
        let mut state = state.clone();
        state.update(&event).unwrap();
        candidates.push((
            Some(event),
            single_player_tables(&state, state.real_time_shanten()).unwrap_or_default(),
        ));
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
        let event = riichi::mjai::Event::Chi {
            actor: state.player_id,
            target: state.last_cans.target_actor,
            pai,
            consumed,
        };
        let mut state = state.clone();
        state.update(&event).unwrap();
        candidates.push((
            Some(event),
            single_player_tables(&state, state.real_time_shanten()).unwrap_or_default(),
        ));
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
        let event = riichi::mjai::Event::Pon {
            actor: state.player_id,
            target: state.last_cans.target_actor,
            pai,
            consumed,
        };
        let mut state = state.clone();
        state.update(&event).unwrap();
        candidates.push((
            Some(event),
            single_player_tables(&state, state.real_time_shanten()).unwrap_or_default(),
        ));
    }
    if state.last_cans.can_daiminkan {
        let tile = state.last_kawa_tile.unwrap();
        let consumed = if tile.is_aka() {
            [tile.deaka(); 3]
        } else {
            [tile.akaize(), tile, tile]
        };
        let event = riichi::mjai::Event::Daiminkan {
            actor: state.player_id,
            target: state.last_cans.target_actor,
            pai: tile,
            consumed,
        };
        let mut state = state.clone();
        state.update(&event).unwrap();
        candidates.push((
            Some(event),
            single_player_tables(&state, state.real_time_shanten()).unwrap_or_default(),
        ));
    }
    if state.last_cans.can_ankan {
        let ankan_candidates = state.ankan_candidates;
        if !ankan_candidates.is_empty() {
            let tile = ankan_candidates[0];
            let event = riichi::mjai::Event::Ankan {
                actor: state.player_id,
                consumed: [tile.akaize(), tile, tile, tile],
            };
            let mut state = state.clone();
            state.update(&event).unwrap();
            candidates.push((
                Some(event),
                single_player_tables(&state, state.real_time_shanten()).unwrap_or_default(),
            ));
        }
    }
    if state.last_cans.can_kakan {
        let kakan_candidates = state.kakan_candidates;
        if !kakan_candidates.is_empty() {
            let tile = kakan_candidates[0];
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
            let event = riichi::mjai::Event::Kakan {
                actor: state.player_id,
                pai,
                consumed,
            };
            let mut state = state.clone();
            state.update(&event).unwrap();
            candidates.push((
                Some(event),
                single_player_tables(&state, state.real_time_shanten()).unwrap_or_default(),
            ));
        }
    }

    candidates
}

pub fn decide_best_action(state: &riichi::state::PlayerState) -> riichi::mjai::Event {
    single_player_tables_after_calls(state)
        .into_iter()
        .max_by_key(|(_, candidates)| {
            if !candidates.is_empty() && !candidates[0].exp_values.is_empty() {
                ((candidates[0].exp_values[0] * candidates[0].win_probs[0]).powi(2) / candidates[0].win_probs[0]) as i32
            } else {
                0
            }
        })
        .map(|(event, candidates)| {
            event.unwrap_or_else(|| {
                let tile = if !candidates.is_empty() {
                    candidates[0].tile
                } else {
                    state.last_self_tsumo.unwrap_or_else(|| {
                        state
                            .discard_candidates_aka()
                            .iter()
                            .enumerate()
                            .filter(|(_, x)| **x)
                            .next()
                            .map(|(tile, _)| riichi::must_tile!(tile))
                            .unwrap_or_default()
                    })
                };
                riichi::mjai::event::Event::Dahai {
                    actor: state.player_id,
                    pai: tile,
                    tsumogiri: state.last_self_tsumo == Some(tile),
                }
            })
        })
        .unwrap_or(riichi::mjai::Event::None)
}

pub fn main() {
    use std::io::BufRead;

    let player_id: u8 = std::env::args().nth(1).unwrap().parse().unwrap();
    let mut state = riichi::state::PlayerState::new(player_id);
    for line in std::io::stdin().lock().lines() {
        let events: Vec<riichi::mjai::Event> = serde_json::from_str(&line.unwrap()).unwrap();
        for event in events {
            state.update(&event).unwrap();
        }
        let event = if state.last_cans.can_agari() {
            riichi::mjai::Event::Hora {
                actor: state.player_id,
                target: state.last_cans.target_actor,
                deltas: None,
                ura_markers: None,
            }
        } else if state.rule_based_ryukyoku() {
            riichi::mjai::Event::Ryukyoku { deltas: None }
        } else if state.last_cans.can_act() {
            decide_best_action(&state)
        } else {
            riichi::mjai::Event::None
        };
        eprintln!("{}", state.brief_info());
        println!("{}", serde_json::to_string(&event).unwrap())
    }
}
