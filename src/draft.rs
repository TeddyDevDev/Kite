//! Ayuda de draft en la selección de campeones.
//!
//! Normas (ver CLAUDE.md):
//! - Solo se usa el CAMPEÓN de cada celda (y la línea asignada de tus aliados, que el cliente ya enseña).
//!   Nunca nombres, PUUID ni nada que identifique a un jugador.
//! - Solo existe durante la selección de campeones. En partida no se muestra nada de los rivales.
//! - Siempre se enseñan varias opciones; la decisión es tuya.

use std::collections::HashMap;

use crate::opgg::ChampData;

pub const ROLES: [&str; 5] = ["top", "jungle", "middle", "bottom", "utility"];

/// Un campeón de la selección (de tu equipo o del rival). `cell` es la casilla, no el jugador.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pick {
    pub cell: i64,
    pub champion_id: i64,
    pub name: String,
    pub alias: String,
    /// Aliados: la línea que enseña el cliente. Rivales: vacío (Kite la adivina).
    pub role: String,
}

/// Lo que se ve ahora mismo en la selección.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picks {
    pub my_role: String,
    pub my_champion: i64,
    pub my_name: String,
    pub my_alias: String,
    /// Tu lado del mapa: 1 = azul (abajo a la izquierda), 2 = rojo, 0 = no se sabe
    pub my_side: i64,
    pub allies: Vec<Pick>,
    pub enemies: Vec<Pick>,
}

impl Picks {
    pub fn is_empty(&self) -> bool {
        self.allies.is_empty() && self.enemies.is_empty() && self.my_champion == 0 && self.my_role.is_empty()
    }
}

/// Reparte las líneas entre los rivales (una por rival, sin repetir), maximizando lo
/// habitual que es cada campeón en su línea. Las líneas puestas a mano se respetan.
/// `rates`: por cada casilla, (línea, % de partidas en esa línea).
pub fn assign_roles(cells: &[(i64, Vec<(String, f64)>)], fixed: &HashMap<i64, String>) -> HashMap<i64, String> {
    let n = cells.len().min(ROLES.len());
    let cells = &cells[..n];
    let mut best: Option<(f64, Vec<usize>)> = None;
    let mut current = Vec::with_capacity(n);
    let mut used = [false; 5];

    fn score(cell: &(i64, Vec<(String, f64)>), role: &str) -> f64 {
        cell.1.iter().find(|(r, _)| r == role).map(|(_, v)| *v).unwrap_or(0.0)
    }

    fn walk(
        i: usize,
        cells: &[(i64, Vec<(String, f64)>)],
        fixed: &HashMap<i64, String>,
        used: &mut [bool; 5],
        current: &mut Vec<usize>,
        total: f64,
        best: &mut Option<(f64, Vec<usize>)>,
    ) {
        if i == cells.len() {
            if best.as_ref().is_none_or(|(b, _)| total > *b + 1e-12) {
                *best = Some((total, current.clone()));
            }
            return;
        }
        let forced = fixed.get(&cells[i].0).and_then(|r| ROLES.iter().position(|x| x == r));
        for (r, role) in ROLES.iter().enumerate() {
            if used[r] || forced.is_some_and(|f| f != r) {
                continue;
            }
            used[r] = true;
            current.push(r);
            walk(i + 1, cells, fixed, used, current, total + score(&cells[i], role), best);
            current.pop();
            used[r] = false;
        }
    }

    walk(0, cells, fixed, &mut used, &mut current, 0.0, &mut best);
    // Si las líneas fijadas a mano chocan entre sí, se ignoran y se reparte normal
    if best.is_none() && !fixed.is_empty() {
        return assign_roles(cells, &HashMap::new());
    }
    best.map(|(_, roles)| cells.iter().zip(roles).map(|(c, r)| (c.0, ROLES[r].to_string())).collect())
        .unwrap_or_default()
}

/// Pone a mano la línea de un rival. Si otro rival estaba fijado en esa línea,
/// se le pasa la que tenía este (intercambio), para no repetir líneas.
pub fn set_manual_role(fixed: &mut HashMap<i64, String>, current: &HashMap<i64, String>, cell: i64, role: &str) {
    let previous = current.get(&cell).cloned().or_else(|| fixed.get(&cell).cloned());
    let other = fixed.iter().find(|(c, r)| **c != cell && r.as_str() == role).map(|(c, _)| *c);
    if let Some(other) = other {
        match previous {
            Some(p) if p != role => {
                fixed.insert(other, p);
            }
            _ => {
                fixed.remove(&other);
            }
        }
    }
    fixed.insert(cell, role.to_string());
}

/// Un campeón sugerido o un duelo, con tu % de victorias.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub champion_id: i64,
    pub name: String,
    pub win_rate: f64,
    pub games: i64,
}

/// Tu % de victorias (y partidas) contra `enemy_id` en la línea, según los datos de los dos.
pub fn lane_matchup(me: Option<&ChampData>, my_id: i64, enemy: Option<&ChampData>, enemy_id: i64) -> Option<(f64, i64)> {
    if let Some(m) = me {
        if let Some(x) = m.strong_against.iter().chain(&m.weak_against).find(|x| x.champion_id == enemy_id) {
            return Some((x.my_win_rate, x.play));
        }
    }
    if let Some(e) = enemy {
        if let Some(x) = e.strong_against.iter().chain(&e.weak_against).find(|x| x.champion_id == my_id) {
            return Some((1.0 - x.my_win_rate, x.play));
        }
    }
    None
}

/// Campeones que mejor le van contra el rival de línea (sacado de sus peores duelos).
pub fn best_against(enemy: &ChampData, exclude: &[i64]) -> Vec<Line> {
    let mut v: Vec<Line> = enemy
        .weak_against
        .iter()
        .filter(|x| !exclude.contains(&x.champion_id))
        .map(|x| Line { champion_id: x.champion_id, name: x.name.clone(), win_rate: 1.0 - x.my_win_rate, games: x.play })
        .collect();
    v.sort_by(|a, b| b.win_rate.total_cmp(&a.win_rate));
    v
}

/// Campeones a evitar contra el rival de línea (sus mejores duelos).
pub fn worst_against(enemy: &ChampData, exclude: &[i64]) -> Vec<Line> {
    let mut v: Vec<Line> = enemy
        .strong_against
        .iter()
        .filter(|x| !exclude.contains(&x.champion_id))
        .map(|x| Line { champion_id: x.champion_id, name: x.name.clone(), win_rate: 1.0 - x.my_win_rate, games: x.play })
        .collect();
    v.sort_by(|a, b| a.win_rate.total_cmp(&b.win_rate));
    v
}

/// Campeones de tu línea que mejor combinan con los aliados ya elegidos.
/// Si un campeón combina con varios aliados, se queda su mejor % y sube en la lista.
pub fn with_team(allies: &[&ChampData], my_role: &str, exclude: &[i64]) -> Vec<Line> {
    let mut found: HashMap<i64, (Line, usize)> = HashMap::new();
    for a in allies {
        for s in a.synergies.iter().filter(|s| s.position == my_role && !exclude.contains(&s.champion_id)) {
            let e = found.entry(s.champion_id).or_insert_with(|| {
                (Line { champion_id: s.champion_id, name: s.name.clone(), win_rate: 0.0, games: 0 }, 0)
            });
            e.1 += 1;
            if s.win_rate > e.0.win_rate {
                e.0.win_rate = s.win_rate;
                e.0.games = s.play;
            }
        }
    }
    let mut v: Vec<(Line, usize)> = found.into_values().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(b.0.win_rate.total_cmp(&a.0.win_rate)));
    v.into_iter().map(|(l, _)| l).collect()
}

/// % de victorias de tu campeón jugando junto a un aliado (si OP.GG lo tiene entre sus sinergias).
pub fn synergy_with(me: Option<&ChampData>, my_id: i64, ally: Option<&ChampData>, ally_id: i64, ally_role: &str) -> Option<f64> {
    let direct = me.and_then(|m| {
        m.synergies.iter().find(|s| s.champion_id == ally_id && (ally_role.is_empty() || s.position == ally_role))
    });
    if let Some(s) = direct {
        return Some(s.win_rate);
    }
    ally.and_then(|a| a.synergies.iter().find(|s| s.champion_id == my_id)).map(|s| s.win_rate)
}

/// Pauta de inicio para junglas (no es una estadística):
/// - buff: azul si tu campeón usa maná (lo necesita para limpiar con habilidades), rojo si no;
/// - dónde queda ese buff según tu lado del mapa;
/// - qué hacer según el duelo con el jungla rival (si se sabe).
pub fn jungle_start(resource: Option<&str>, my_side: i64, duel: Option<f64>) -> Option<String> {
    let mana = resource?.eq_ignore_ascii_case("mana");
    let (buff, why) = if mana { ("azul", "usas maná") } else { ("rojo", "no dependes del maná") };
    // Lado azul: su azul está arriba y su rojo abajo. Lado rojo: al revés.
    let place = match (my_side, mana) {
        (1, true) | (2, false) => " (arriba)",
        (1, false) | (2, true) => " (abajo)",
        _ => "",
    };
    let mut text = format!("Empieza en {buff}{place}: {why}.");
    match duel {
        Some(wr) if wr <= 0.485 => text.push_str(" Su jungla te gana al principio: no invadas y vigila tu otro buff."),
        Some(wr) if wr >= 0.515 => text.push_str(" Le ganas al principio: con tu equipo puedes invadirle o robarle un buff."),
        _ => {}
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::opgg::{Matchup, Synergy};

    fn rates(v: &[(&str, f64)]) -> Vec<(String, f64)> {
        v.iter().map(|(r, x)| (r.to_string(), *x)).collect()
    }

    #[test]
    fn inicio_de_jungla() {
        let t = jungle_start(Some("Mana"), 1, None).unwrap();
        assert!(t.starts_with("Empieza en azul (arriba)"));
        let t = jungle_start(Some("Energy"), 1, Some(0.45)).unwrap();
        assert!(t.starts_with("Empieza en rojo (abajo)") && t.contains("no invadas"));
        let t = jungle_start(Some("None"), 2, Some(0.55)).unwrap();
        assert!(t.starts_with("Empieza en rojo (arriba)") && t.contains("invadirle"));
        assert!(jungle_start(Some("Mana"), 0, None).unwrap().starts_with("Empieza en azul:"));
        assert_eq!(jungle_start(None, 1, None), None);
    }

    #[test]
    fn reparte_lineas_sin_repetir() {
        // Lux suele ir de support, pero también de mid; Brand igual. Zed solo mid.
        let cells = vec![
            (1, rates(&[("utility", 0.6), ("middle", 0.4)])),
            (2, rates(&[("middle", 0.95)])),
            (3, rates(&[("utility", 0.5), ("middle", 0.3), ("jungle", 0.2)])),
        ];
        let r = assign_roles(&cells, &HashMap::new());
        assert_eq!(r[&2], "middle");
        assert_eq!(r[&1], "utility");
        assert_eq!(r[&3], "jungle");
    }

    #[test]
    fn respeta_la_linea_puesta_a_mano() {
        let cells = vec![(1, rates(&[("utility", 0.6), ("middle", 0.4)])), (2, rates(&[("middle", 0.9), ("utility", 0.1)]))];
        let mut fixed = HashMap::new();
        let auto = assign_roles(&cells, &fixed);
        assert_eq!(auto[&1], "utility");
        // Dices que Lux va mid: el otro baja al hueco que queda libre
        set_manual_role(&mut fixed, &auto, 1, "middle");
        let r = assign_roles(&cells, &fixed);
        assert_eq!(r[&1], "middle");
        assert_eq!(r[&2], "utility");
    }

    #[test]
    fn intercambia_si_dos_estaban_fijados() {
        let cells = vec![(1, rates(&[("top", 1.0)])), (2, rates(&[("middle", 1.0)]))];
        let mut fixed = HashMap::new();
        let now = assign_roles(&cells, &fixed);
        set_manual_role(&mut fixed, &now, 1, "top");
        let now = assign_roles(&cells, &fixed);
        set_manual_role(&mut fixed, &now, 2, "middle");
        let now = assign_roles(&cells, &fixed);
        set_manual_role(&mut fixed, &now, 1, "middle");
        let r = assign_roles(&cells, &fixed);
        assert_eq!(r[&1], "middle");
        assert_eq!(r[&2], "top");
    }

    #[test]
    fn sin_datos_reparte_igual() {
        let cells = vec![(1, vec![]), (2, vec![])];
        let r = assign_roles(&cells, &HashMap::new());
        assert_eq!(r.len(), 2);
        assert_ne!(r[&1], r[&2]);
    }

    fn champ(id: i64, strong: &[(i64, f64)], weak: &[(i64, f64)]) -> ChampData {
        let m = |v: &[(i64, f64)]| {
            v.iter().map(|(c, w)| Matchup { champion_id: *c, name: format!("C{c}"), my_win_rate: *w, play: 100 }).collect()
        };
        ChampData { champion_id: id, strong_against: m(strong), weak_against: m(weak), ..Default::default() }
    }

    #[test]
    fn duelo_desde_los_dos_lados() {
        let ahri = champ(103, &[(54, 0.62)], &[(950, 0.46)]);
        let lux = champ(99, &[(103, 0.55)], &[]);
        assert_eq!(lane_matchup(Some(&ahri), 103, None, 54), Some((0.62, 100)));
        // Ahri no tiene a Lux en sus datos, pero Lux sí a Ahri (Lux gana el 55%)
        let (wr, _) = lane_matchup(Some(&ahri), 103, Some(&lux), 99).unwrap();
        assert!((wr - 0.45).abs() < 1e-9);
        assert_eq!(lane_matchup(None, 103, None, 99), None);
    }

    #[test]
    fn mejores_y_peores_picks() {
        let lux = champ(99, &[(1, 0.58), (2, 0.53)], &[(3, 0.45), (4, 0.48)]);
        let best = best_against(&lux, &[]);
        assert_eq!(best[0].champion_id, 3);
        assert!((best[0].win_rate - 0.55).abs() < 1e-9);
        assert_eq!(best_against(&lux, &[3])[0].champion_id, 4);
        assert_eq!(worst_against(&lux, &[])[0].champion_id, 1);
    }

    #[test]
    fn combina_con_tu_equipo() {
        let syn = |c: i64, pos: &str, wr: f64| Synergy { champion_id: c, name: format!("C{c}"), position: pos.into(), win_rate: wr, play: 50 };
        let a = ChampData { synergies: vec![syn(10, "middle", 0.53), syn(11, "middle", 0.55), syn(12, "top", 0.6)], ..Default::default() };
        let b = ChampData { synergies: vec![syn(10, "middle", 0.52)], ..Default::default() };
        let v = with_team(&[&a, &b], "middle", &[]);
        // C10 combina con los dos aliados: va primero
        assert_eq!(v.iter().map(|l| l.champion_id).collect::<Vec<_>>(), vec![10, 11]);
        assert_eq!(synergy_with(Some(&a), 1, None, 12, "top"), Some(0.6));
        assert_eq!(synergy_with(Some(&a), 1, None, 12, "middle"), None);
    }
}
