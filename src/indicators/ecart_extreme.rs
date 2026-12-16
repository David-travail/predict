//! Écart à l'extrême (principe du « Chandelier exit ») : la clôture s'éloigne de plus de
//! k × ATR du plus haut (baisse) ou du plus bas (hausse) des N dernières bougies.

use crate::core::modeles::{Bougie, DirectionAlerte};
use crate::indicators::atr::calculer_atr;

/// Mesure de l'écart sur la dernière bougie.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EcartExtreme {
    pub plus_haut: f64,
    pub plus_bas: f64,
    pub atr: f64,
    /// Clôture < plus haut − k × ATR.
    pub baisse: bool,
    /// Clôture > plus bas + k × ATR.
    pub hausse: bool,
}

impl EcartExtreme {
    /// Indique si l'écart est franchi dans un sens.
    pub fn franchi(&self, direction: DirectionAlerte) -> bool {
        match direction {
            DirectionAlerte::Baisse => self.baisse,
            DirectionAlerte::Hausse => self.hausse,
        }
    }
}

/// Calcule l'écart à l'extrême sur la dernière bougie.
///
/// Entrées : bougies chronologiques, nombre N de bougies (fenêtre des extrêmes et période de
/// l'ATR) et multiplicateur k.
/// Sortie : mesure, ou `None` si l'historique est trop court pour l'ATR.
pub fn calculer_ecart(
    bougies: &[Bougie],
    periode: usize,
    multiplicateur: f64,
) -> Option<EcartExtreme> {
    let atr = calculer_atr(bougies, periode)?;
    let fenetre = &bougies[bougies.len() - periode..];
    let plus_haut = fenetre.iter().map(|b| b.haut).fold(f64::MIN, f64::max);
    let plus_bas = fenetre.iter().map(|b| b.bas).fold(f64::MAX, f64::min);
    let cloture = bougies.last()?.cloture;
    Some(EcartExtreme {
        plus_haut,
        plus_bas,
        atr,
        baisse: cloture < plus_haut - multiplicateur * atr,
        hausse: cloture > plus_bas + multiplicateur * atr,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::indicators::atr::tests::serie;

    #[test]
    fn baisse_franche_depuis_le_sommet() {
        // Amplitude 2 (ATR 2) ; sommet 31, clôture 20 : 20 < 31 − 3 × 2.
        let mut clotures = vec![30.0; 20];
        clotures.extend([28.0, 25.0, 22.0, 20.0]);
        let ecart = calculer_ecart(&serie(&clotures), 10, 3.0).unwrap();
        assert!(ecart.baisse);
        assert!(!ecart.hausse);
        assert_eq!(ecart.plus_haut, 31.0);
    }

    #[test]
    fn rien_dans_un_marche_calme() {
        let ecart = calculer_ecart(&serie(&[30.0; 30]), 10, 3.0).unwrap();
        assert!(!ecart.baisse && !ecart.hausse);
        assert!(!ecart.franchi(DirectionAlerte::Baisse));
    }

    #[test]
    fn hausse_franche_depuis_le_creux() {
        let mut clotures = vec![10.0; 20];
        clotures.extend([12.0, 15.0, 18.0, 21.0]);
        let ecart = calculer_ecart(&serie(&clotures), 10, 3.0).unwrap();
        assert!(ecart.franchi(DirectionAlerte::Hausse));
    }

    #[test]
    fn limite_exacte_non_franchie_et_historique_court() {
        // ATR 2, plus haut 31, clôture 30 : seuil 31 − 0,5 × 2 = 30 non franchi (strict).
        let bougies = serie(&[30.0; 30]);
        assert!(!calculer_ecart(&bougies, 10, 0.5).unwrap().baisse);
        assert!(calculer_ecart(&bougies, 10, 0.4).unwrap().baisse);
        assert!(calculer_ecart(&serie(&[30.0; 5]), 10, 3.0).is_none());
    }
}
