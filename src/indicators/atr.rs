//! Average True Range (ATR) de Wilder : amplitude moyenne des bougies, écarts entre séances compris.

use crate::core::modeles::Bougie;

/// Calcule le « vrai intervalle » (True Range) d'une bougie.
///
/// Entrées : bougie courante et clôture de la bougie précédente.
/// Sortie : max(haut − bas, |haut − clôture précédente|, |bas − clôture précédente|).
pub fn vrai_intervalle(bougie: &Bougie, cloture_precedente: f64) -> f64 {
    (bougie.haut - bougie.bas)
        .max((bougie.haut - cloture_precedente).abs())
        .max((bougie.bas - cloture_precedente).abs())
}

/// Calcule la série ATR de Wilder, alignée sur les bougies.
///
/// Amorçage : moyenne des `periode` premiers vrais intervalles (bougies 1 à `periode`) ;
/// ensuite `ATR = (ATR_préc × (période − 1) + TR) / période`.
///
/// Entrées : bougies chronologiques et période (> 0).
/// Sortie : vecteur de même longueur que `bougies` ; `None` tant que l'ATR n'est pas défini
/// (indices < `periode`). Vecteur de `None` si l'historique est trop court.
pub fn serie_atr(bougies: &[Bougie], periode: usize) -> Vec<Option<f64>> {
    let mut serie = vec![None; bougies.len()];
    if periode == 0 || bougies.len() < periode + 1 {
        return serie;
    }
    let tr = |i: usize| vrai_intervalle(&bougies[i], bougies[i - 1].cloture);
    let mut atr = (1..=periode).map(tr).sum::<f64>() / periode as f64;
    serie[periode] = Some(atr);
    for (i, valeur) in serie.iter_mut().enumerate().skip(periode + 1) {
        atr = (atr * (periode as f64 - 1.0) + tr(i)) / periode as f64;
        *valeur = Some(atr);
    }
    serie
}

/// Dernière valeur de l'ATR de Wilder.
///
/// Entrées : bougies chronologiques et période.
/// Sortie : ATR de la dernière bougie, ou `None` si l'historique est trop court.
pub fn calculer_atr(bougies: &[Bougie], periode: usize) -> Option<f64> {
    serie_atr(bougies, periode).last().copied().flatten()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};

    /// Bougie de test : ouverture = clôture précédente approximée par la clôture.
    pub(crate) fn bougie(i: usize, haut: f64, bas: f64, cloture: f64) -> Bougie {
        Bougie {
            symbole: "TEST".into(),
            unite_temps: "1d".into(),
            instant_ouverture: Utc.timestamp_opt(i as i64 * 86_400, 0).unwrap(),
            ouverture: cloture,
            haut,
            bas,
            cloture,
            volume: 1.0,
            cloturee: true,
        }
    }

    /// Série de bougies construite depuis des clôtures, avec haut/bas à ±1.
    pub(crate) fn serie(clotures: &[f64]) -> Vec<Bougie> {
        clotures
            .iter()
            .enumerate()
            .map(|(i, c)| bougie(i, c + 1.0, c - 1.0, *c))
            .collect()
    }

    #[test]
    fn vrai_intervalle_tient_compte_des_ecarts() {
        let b = bougie(0, 12.0, 10.0, 11.0);
        assert_eq!(vrai_intervalle(&b, 11.0), 2.0);
        assert_eq!(vrai_intervalle(&b, 5.0), 7.0); // écart haussier
        assert_eq!(vrai_intervalle(&b, 15.0), 5.0); // écart baissier
    }

    #[test]
    fn atr_constant_sur_amplitude_constante() {
        let bougies = serie(&[10.0; 20]);
        let atr = serie_atr(&bougies, 5);
        assert!(atr[..5].iter().all(Option::is_none));
        assert!(atr[5..].iter().all(|v| (v.unwrap() - 2.0).abs() < 1e-12));
        assert_eq!(calculer_atr(&bougies, 5), Some(2.0));
    }

    #[test]
    fn lissage_de_wilder() {
        // TR : 2, 2, puis 8 (écart) : ATR(2) = 2, puis (2 × 1 + 8) / 2 = 5.
        let bougies = vec![
            bougie(0, 11.0, 9.0, 10.0),
            bougie(1, 11.0, 9.0, 10.0),
            bougie(2, 11.0, 9.0, 10.0),
            bougie(3, 18.0, 16.0, 17.0),
        ];
        let atr = serie_atr(&bougies, 2);
        assert_eq!(atr[2], Some(2.0));
        assert_eq!(atr[3], Some(5.0));
    }

    #[test]
    fn historique_trop_court_ou_periode_nulle() {
        let bougies = serie(&[10.0; 3]);
        assert!(serie_atr(&bougies, 3).iter().all(Option::is_none));
        assert_eq!(calculer_atr(&bougies, 0), None);
        assert_eq!(calculer_atr(&[], 14), None);
    }
}
