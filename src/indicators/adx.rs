//! Average Directional Index (ADX) : mesure la force d'une tendance, sans en donner le sens.
//! Les indicateurs directionnels DI+ et DI− en donnent le sens ; leur croisement et la pente
//! de l'ADX servent de signaux précoces.

use crate::core::modeles::{Bougie, DirectionAlerte};
use crate::indicators::atr::vrai_intervalle;

/// Nombre de bougies sur lesquelles l'ADX doit monter pour que sa pente soit jugée haussière.
pub const BOUGIES_PENTE_ADX: usize = 3;

/// Mesures ADX de la dernière bougie.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MesureAdx {
    pub adx: f64,
    pub di_plus: f64,
    pub di_moins: f64,
    /// Sens du dernier croisement DI+/DI− et nombre de bougies écoulées depuis (0 = sur la
    /// dernière bougie) ; `None` si aucun croisement dans l'historique.
    pub croisement: Option<(DirectionAlerte, usize)>,
    /// Vrai si l'ADX monte sur chacune des `BOUGIES_PENTE_ADX` dernières bougies.
    pub adx_en_hausse: bool,
}

/// Séries alignées sur les bougies (valeur `None` tant qu'elle n'est pas définie).
struct SeriesAdx {
    adx: Vec<Option<f64>>,
    di_plus: Vec<Option<f64>>,
    di_moins: Vec<Option<f64>>,
}

/// Calcule les séries ADX, DI+ et DI− (lissage de Wilder).
fn calculer_series(bougies: &[Bougie], periode: usize) -> Option<SeriesAdx> {
    let bougies_requises = periode.checked_mul(2)?;
    if periode == 0 || bougies.len() < bougies_requises {
        return None;
    }
    let n = bougies.len();
    let mut series = SeriesAdx {
        adx: vec![None; n],
        di_plus: vec![None; n],
        di_moins: vec![None; n],
    };

    let mut tr_lisse = 0.0;
    let mut dm_positif_lisse = 0.0;
    let mut dm_negatif_lisse = 0.0;
    let mut valeurs_dx = Vec::with_capacity(periode);
    let mut adx: Option<f64> = None;

    for indice in 1..n {
        let courante = &bougies[indice];
        let precedente = &bougies[indice - 1];
        let plage_vraie = vrai_intervalle(courante, precedente.cloture);

        let mouvement_haussier = courante.haut - precedente.haut;
        let mouvement_baissier = precedente.bas - courante.bas;
        let dm_positif = if mouvement_haussier > mouvement_baissier && mouvement_haussier > 0.0 {
            mouvement_haussier
        } else {
            0.0
        };
        let dm_negatif = if mouvement_baissier > mouvement_haussier && mouvement_baissier > 0.0 {
            mouvement_baissier
        } else {
            0.0
        };

        if indice <= periode {
            tr_lisse += plage_vraie;
            dm_positif_lisse += dm_positif;
            dm_negatif_lisse += dm_negatif;
        } else {
            tr_lisse = tr_lisse - tr_lisse / periode as f64 + plage_vraie;
            dm_positif_lisse = dm_positif_lisse - dm_positif_lisse / periode as f64 + dm_positif;
            dm_negatif_lisse = dm_negatif_lisse - dm_negatif_lisse / periode as f64 + dm_negatif;
        }

        if indice >= periode {
            let (di_positif, di_negatif) = if tr_lisse == 0.0 {
                (0.0, 0.0)
            } else {
                (
                    100.0 * dm_positif_lisse / tr_lisse,
                    100.0 * dm_negatif_lisse / tr_lisse,
                )
            };
            series.di_plus[indice] = Some(di_positif);
            series.di_moins[indice] = Some(di_negatif);
            let somme_di = di_positif + di_negatif;
            let dx = if somme_di == 0.0 {
                0.0
            } else {
                100.0 * (di_positif - di_negatif).abs() / somme_di
            };

            if let Some(adx_precedent) = adx {
                adx = Some((adx_precedent * (periode - 1) as f64 + dx) / periode as f64);
            } else {
                valeurs_dx.push(dx);
                if valeurs_dx.len() == periode {
                    adx = Some(valeurs_dx.iter().sum::<f64>() / periode as f64);
                }
            }
            series.adx[indice] = adx;
        }
    }
    Some(series)
}

/// Calcule l'ADX de la dernière bougie.
///
/// Entrées : bougies chronologiques et période (lissage de Wilder).
/// Sortie : ADX entre 0 et 100, ou `None` s'il y a moins de 2 × `periode` bougies.
// API historique conservée ; le moteur utilise `calculer_adx_detaille`.
#[allow(dead_code)]
pub fn calculer_adx(bougies: &[Bougie], periode: usize) -> Option<f64> {
    calculer_series(bougies, periode)?
        .adx
        .last()
        .copied()
        .flatten()
}

/// Calcule l'ADX, les DI, le dernier croisement DI+/DI− et la pente de l'ADX.
///
/// Un croisement baissier est le passage de DI− au-dessus de DI+ (haussier : l'inverse).
///
/// Entrées : bougies chronologiques et période.
/// Sortie : mesures de la dernière bougie, ou `None` si l'historique est trop court.
pub fn calculer_adx_detaille(bougies: &[Bougie], periode: usize) -> Option<MesureAdx> {
    let series = calculer_series(bougies, periode)?;
    let n = bougies.len();
    let adx = series.adx[n - 1]?;
    let di_plus = series.di_plus[n - 1]?;
    let di_moins = series.di_moins[n - 1]?;

    let mut croisement = None;
    for i in (1..n).rev() {
        let (Some(p), Some(m), Some(p_prec), Some(m_prec)) = (
            series.di_plus[i],
            series.di_moins[i],
            series.di_plus[i - 1],
            series.di_moins[i - 1],
        ) else {
            break;
        };
        if p_prec >= m_prec && m > p {
            croisement = Some((DirectionAlerte::Baisse, n - 1 - i));
            break;
        }
        if m_prec >= p_prec && p > m {
            croisement = Some((DirectionAlerte::Hausse, n - 1 - i));
            break;
        }
    }

    let adx_en_hausse = n > BOUGIES_PENTE_ADX
        && (n - 1 - BOUGIES_PENTE_ADX..n - 1)
            .all(|i| matches!((series.adx[i], series.adx[i + 1]), (Some(a), Some(b)) if b > a));

    Some(MesureAdx {
        adx,
        di_plus,
        di_moins,
        croisement,
        adx_en_hausse,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::indicators::atr::tests::bougie;
    use chrono::{TimeZone, Utc};

    fn creer_bougies_haussieres(nombre: usize) -> Vec<Bougie> {
        (0..nombre)
            .map(|indice| {
                let prix = indice as f64 * 2.0;
                Bougie {
                    symbole: "TEST".to_string(),
                    unite_temps: "1m".to_string(),
                    instant_ouverture: Utc.timestamp_opt(indice as i64, 0).single().unwrap(),
                    ouverture: prix + 8.5,
                    haut: prix + 10.0,
                    bas: prix + 8.0,
                    cloture: prix + 9.0,
                    volume: 1.0,
                    cloturee: true,
                }
            })
            .collect()
    }

    #[test]
    fn calcule_adx_wilder_pour_une_tendance_haussiere_reguliere() {
        let bougies = creer_bougies_haussieres(4);

        assert_eq!(calculer_adx(&bougies, 2), Some(100.0));
        assert_eq!(calculer_adx(&bougies[..3], 2), None);
        assert_eq!(calculer_adx(&bougies, 0), None);
    }

    /// Hausse régulière puis baisse régulière de même pente.
    fn hausse_puis_baisse(montee: usize, descente: usize) -> Vec<Bougie> {
        let mut prix = 100.0;
        let mut bougies = Vec::new();
        for i in 0..montee + descente {
            prix += if i < montee { 2.0 } else { -2.0 };
            bougies.push(bougie(i, prix + 1.0, prix - 1.0, prix));
        }
        bougies
    }

    #[test]
    fn detaille_concorde_avec_l_adx_simple() {
        let bougies = hausse_puis_baisse(30, 10);
        let mesure = calculer_adx_detaille(&bougies, 14).unwrap();
        assert_eq!(Some(mesure.adx), calculer_adx(&bougies, 14));
    }

    #[test]
    fn hausse_reguliere_di_plus_dominant_et_adx_en_hausse() {
        let bougies = hausse_puis_baisse(40, 0);
        let mesure = calculer_adx_detaille(&bougies, 5).unwrap();
        assert!(mesure.di_plus > mesure.di_moins);
        assert!(mesure.adx_en_hausse || mesure.adx > 99.0);
    }

    #[test]
    fn detecte_le_croisement_baissier_apres_un_sommet() {
        let bougies = hausse_puis_baisse(30, 8);
        let mesure = calculer_adx_detaille(&bougies, 5).unwrap();
        assert!(mesure.di_moins > mesure.di_plus);
        let (sens, depuis) = mesure.croisement.unwrap();
        assert_eq!(sens, DirectionAlerte::Baisse);
        assert!(depuis < 8, "croisement après le sommet, {depuis} bougies");
    }

    #[test]
    fn aucun_croisement_sur_une_hausse_pure() {
        let bougies = hausse_puis_baisse(30, 0);
        let mesure = calculer_adx_detaille(&bougies, 5).unwrap();
        assert!(!matches!(
            mesure.croisement,
            Some((DirectionAlerte::Baisse, _))
        ));
    }

    #[test]
    fn historique_trop_court() {
        let bougies = hausse_puis_baisse(5, 0);
        assert!(calculer_adx_detaille(&bougies, 5).is_none());
    }
}
