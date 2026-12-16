//! Divergence RSI : le prix fait un nouvel extrême pivot que le RSI ne confirme pas.

use crate::core::modeles::{Bougie, DirectionAlerte};
use crate::indicators::pivots::{TypePivot, detecter_pivots, deux_derniers};
use crate::indicators::rsi::serie_rsi;

/// Divergence en cours sur la dernière bougie.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Divergence {
    pub direction: DirectionAlerte,
    /// Bougies écoulées depuis le second pivot.
    pub age: usize,
}

/// Détecte une divergence RSI encore valable.
///
/// Baissière : les deux derniers plus hauts pivots montent (prix) pendant que le RSI à ces
/// pivots baisse. Haussière : les deux derniers plus bas pivots descendent pendant que le RSI
/// monte. La divergence reste valable `validite` bougies après le second pivot ; si les deux
/// sens sont valables, la plus récente l'emporte.
///
/// Entrées : bougies chronologiques, période du RSI, fenêtre des pivots et validité.
/// Sortie : divergence en cours, ou `None`.
pub fn detecter_divergence(
    bougies: &[Bougie],
    periode_rsi: usize,
    fenetre: usize,
    validite: usize,
) -> Option<Divergence> {
    let derniere = bougies.len().checked_sub(1)?;
    let clotures: Vec<f64> = bougies.iter().map(|b| b.cloture).collect();
    let rsi = serie_rsi(&clotures, periode_rsi);
    let pivots = detecter_pivots(bougies, fenetre);

    let chercher = |nature: TypePivot, direction: DirectionAlerte| {
        let (Some(a), Some(b)) = deux_derniers(&pivots, nature) else {
            return None;
        };
        let (Some(rsi_a), Some(rsi_b)) = (rsi[a.indice], rsi[b.indice]) else {
            return None;
        };
        let diverge = match direction {
            DirectionAlerte::Baisse => b.prix > a.prix && rsi_b < rsi_a,
            DirectionAlerte::Hausse => b.prix < a.prix && rsi_b > rsi_a,
        };
        let age = derniere - b.indice;
        (diverge && age <= validite).then_some(Divergence { direction, age })
    };
    match (
        chercher(TypePivot::Haut, DirectionAlerte::Baisse),
        chercher(TypePivot::Bas, DirectionAlerte::Hausse),
    ) {
        (Some(b), Some(h)) => Some(if b.age <= h.age { b } else { h }),
        (b, h) => b.or(h),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::indicators::atr::tests::serie;

    /// Forte hausse jusqu'à 50, repli, puis hausse molle jusqu'à 52 : RSI plus faible au
    /// second sommet.
    fn sommets_divergents() -> Vec<f64> {
        let mut c: Vec<f64> = (0..20).map(|i| 10.0 + i as f64 * 2.0).collect(); // → 48
        c.push(50.0);
        c.extend([46.0, 42.0, 40.0, 41.0, 42.0]);
        c.extend([
            43.0, 44.0, 44.5, 45.0, 45.5, 46.0, 46.5, 47.0, 47.5, 48.0, 49.0, 50.0, 51.0, 52.0,
        ]);
        c.extend([50.0, 48.0, 47.0]);
        c
    }

    #[test]
    fn divergence_baissiere_entre_deux_sommets() {
        let bougies = serie(&sommets_divergents());
        let d = detecter_divergence(&bougies, 5, 3, 10).unwrap();
        assert_eq!(d.direction, DirectionAlerte::Baisse);
        assert_eq!(d.age, 3);
    }

    #[test]
    fn divergence_perimee() {
        let mut clotures = sommets_divergents();
        clotures.extend([46.0, 45.0, 44.0, 43.0, 42.5, 42.0, 41.5, 41.0]);
        let bougies = serie(&clotures);
        assert!(
            detecter_divergence(&bougies, 5, 3, 5)
                .is_none_or(|d| d.direction != DirectionAlerte::Baisse)
        );
    }

    #[test]
    fn divergence_haussiere_symetrique() {
        let inverse: Vec<f64> = sommets_divergents().iter().map(|c| 100.0 - c).collect();
        let d = detecter_divergence(&serie(&inverse), 5, 3, 10).unwrap();
        assert_eq!(d.direction, DirectionAlerte::Hausse);
    }

    #[test]
    fn aucune_sur_une_tendance_reguliere_ou_historique_court() {
        let hausse: Vec<f64> = (0..40).map(|i| 10.0 + i as f64).collect();
        assert!(detecter_divergence(&serie(&hausse), 5, 3, 10).is_none());
        assert!(detecter_divergence(&[], 5, 3, 10).is_none());
    }
}
