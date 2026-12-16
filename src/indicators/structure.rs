//! Cassure de structure : la clôture franchit le dernier pivot opposé (plus bas pour une
//! baisse, plus haut pour une hausse).

use crate::core::modeles::{Bougie, DirectionAlerte};
use crate::indicators::pivots::{TypePivot, detecter_pivots, deux_derniers};

/// Résultat de l'analyse de structure sur la dernière bougie.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CassureStructure {
    pub direction: DirectionAlerte,
    /// Niveau franchi (prix du pivot).
    pub niveau: f64,
    /// Vrai si la structure était déjà dégradée : plus haut pivot inférieur au précédent pour
    /// une baisse (plus bas pivot supérieur au précédent pour une hausse).
    pub structure_inversee: bool,
}

/// Détecte une cassure de structure sur la dernière bougie.
///
/// Baissière : clôture sous le dernier plus bas pivot confirmé. Haussière : clôture au-dessus
/// du dernier plus haut pivot confirmé. Si les deux sont vraies (pivots très anciens), la plus
/// récente des deux références l'emporte.
///
/// Entrées : bougies chronologiques et fenêtre des pivots.
/// Sortie : cassure en cours, ou `None`.
pub fn detecter_cassure(bougies: &[Bougie], fenetre: usize) -> Option<CassureStructure> {
    let cloture = bougies.last()?.cloture;
    let pivots = detecter_pivots(bougies, fenetre);
    let (haut_prec, haut) = deux_derniers(&pivots, TypePivot::Haut);
    let (bas_prec, bas) = deux_derniers(&pivots, TypePivot::Bas);

    let baisse = bas.filter(|b| cloture < b.prix).map(|b| {
        (
            b.indice,
            CassureStructure {
                direction: DirectionAlerte::Baisse,
                niveau: b.prix,
                structure_inversee: matches!((haut_prec, haut), (Some(a), Some(d)) if d.prix < a.prix),
            },
        )
    });
    let hausse = haut.filter(|h| cloture > h.prix).map(|h| {
        (
            h.indice,
            CassureStructure {
                direction: DirectionAlerte::Hausse,
                niveau: h.prix,
                structure_inversee: matches!((bas_prec, bas), (Some(a), Some(d)) if d.prix > a.prix),
            },
        )
    });
    match (baisse, hausse) {
        (Some(b), Some(h)) => Some(if b.0 >= h.0 { b.1 } else { h.1 }),
        (b, h) => b.or(h).map(|(_, c)| c),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::indicators::atr::tests::serie;

    #[test]
    fn cassure_baissiere_sous_le_dernier_creux() {
        // Hausse, sommet 30, creux 20, sommet plus bas 26, puis chute sous 20.
        let clotures = [
            10.0, 15.0, 20.0, 25.0, 30.0, 27.0, 24.0, 21.0, 22.0, 24.0, 26.0, 24.0, 22.0, 21.0,
            18.0,
        ];
        let cassure = detecter_cassure(&serie(&clotures), 2).unwrap();
        assert_eq!(cassure.direction, DirectionAlerte::Baisse);
        assert_eq!(cassure.niveau, 20.0); // bas du creux à 21 − 1
        assert!(cassure.structure_inversee);
    }

    #[test]
    fn cassure_haussiere_au_dessus_du_dernier_sommet() {
        let clotures = [
            30.0, 25.0, 20.0, 15.0, 10.0, 13.0, 16.0, 19.0, 18.0, 16.0, 14.0, 16.0, 18.0, 19.0,
            22.0,
        ];
        let cassure = detecter_cassure(&serie(&clotures), 2).unwrap();
        assert_eq!(cassure.direction, DirectionAlerte::Hausse);
        assert_eq!(cassure.niveau, 20.0);
    }

    #[test]
    fn pas_de_cassure_dans_le_range() {
        let clotures = [
            10.0, 15.0, 20.0, 15.0, 10.0, 15.0, 20.0, 15.0, 10.0, 15.0, 16.0,
        ];
        assert!(detecter_cassure(&serie(&clotures), 2).is_none());
        assert!(detecter_cassure(&[], 2).is_none());
        assert!(detecter_cassure(&serie(&[10.0, 11.0]), 2).is_none());
    }
}
