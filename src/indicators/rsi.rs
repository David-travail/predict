//! RSI (Relative Strength Index) de Wilder : rapport entre hausses et baisses récentes, de 0 à 100.

/// Calcule la série RSI de Wilder, alignée sur les prix.
///
/// Amorçage : moyennes simples des hausses et des baisses des `periode` premières variations ;
/// ensuite `moyenne = (moyenne_préc × (période − 1) + variation) / période`.
/// RSI = 100 − 100 / (1 + hausses/baisses) ; 100 sans baisse, 50 sans aucune variation.
///
/// Entrées : clôtures chronologiques et période (> 0).
/// Sortie : vecteur de même longueur que `prix`, `None` avant l'indice `periode`.
pub fn serie_rsi(prix: &[f64], periode: usize) -> Vec<Option<f64>> {
    let mut serie = vec![None; prix.len()];
    if periode == 0 || prix.len() < periode + 1 {
        return serie;
    }
    let variation = |i: usize| prix[i] - prix[i - 1];
    let mut hausse = (1..=periode).map(|i| variation(i).max(0.0)).sum::<f64>() / periode as f64;
    let mut baisse = (1..=periode).map(|i| (-variation(i)).max(0.0)).sum::<f64>() / periode as f64;
    let rsi = |hausse: f64, baisse: f64| {
        if baisse == 0.0 {
            if hausse == 0.0 { 50.0 } else { 100.0 }
        } else {
            100.0 - 100.0 / (1.0 + hausse / baisse)
        }
    };
    serie[periode] = Some(rsi(hausse, baisse));
    for (i, valeur) in serie.iter_mut().enumerate().skip(periode + 1) {
        let v = variation(i);
        hausse = (hausse * (periode as f64 - 1.0) + v.max(0.0)) / periode as f64;
        baisse = (baisse * (periode as f64 - 1.0) + (-v).max(0.0)) / periode as f64;
        *valeur = Some(rsi(hausse, baisse));
    }
    serie
}

/// Dernière valeur du RSI.
///
/// Entrées : clôtures et période.
/// Sortie : RSI de la dernière clôture, ou `None` si l'historique est trop court.
pub fn calculer_rsi(prix: &[f64], periode: usize) -> Option<f64> {
    serie_rsi(prix, periode).last().copied().flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extremes_et_neutre() {
        let hausse: Vec<f64> = (0..30).map(|i| i as f64).collect();
        let baisse: Vec<f64> = (0..30).map(|i| 100.0 - i as f64).collect();
        assert_eq!(calculer_rsi(&hausse, 14), Some(100.0));
        assert_eq!(calculer_rsi(&baisse, 14), Some(0.0));
        assert_eq!(calculer_rsi(&[10.0; 30], 14), Some(50.0));
    }

    #[test]
    fn alternance_reguliere_proche_de_50() {
        let prix: Vec<f64> = (0..60)
            .map(|i| if i % 2 == 0 { 10.0 } else { 11.0 })
            .collect();
        let rsi = calculer_rsi(&prix, 14).unwrap();
        assert!((rsi - 50.0).abs() < 5.0, "{rsi}");
    }

    #[test]
    fn valeur_de_reference() {
        // Variations : +2, −1 sur 2 périodes : hausses 1, baisses 0,5 → RS 2 → RSI 66,67.
        let rsi = calculer_rsi(&[10.0, 12.0, 11.0], 2).unwrap();
        assert!((rsi - 200.0 / 3.0).abs() < 1e-9);
    }

    #[test]
    fn historique_trop_court() {
        assert_eq!(calculer_rsi(&[1.0, 2.0], 2), None);
        assert_eq!(calculer_rsi(&[1.0, 2.0, 3.0], 0), None);
        assert!(serie_rsi(&[1.0; 5], 14).iter().all(Option::is_none));
    }
}
