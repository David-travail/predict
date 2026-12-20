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
    pub cloture: f64,
    /// Clôture < plus haut − k × ATR.
    pub baisse: bool,
    /// Clôture > plus bas + k × ATR.
    pub hausse: bool,
    /// Bougies écoulées depuis le plus haut (0 = dernière bougie).
    pub age_plus_haut: usize,
    /// Bougies écoulées depuis le plus bas (0 = dernière bougie).
    pub age_plus_bas: usize,
}

impl EcartExtreme {
    /// Indique si l'écart est franchi dans un sens.
    pub fn franchi(&self, direction: DirectionAlerte) -> bool {
        match direction {
            DirectionAlerte::Baisse => self.baisse,
            DirectionAlerte::Hausse => self.hausse,
        }
    }

    /// Sens retenu pour le signal. Sur une fenêtre très large, la clôture peut être à la fois
    /// loin du plus haut et loin du plus bas : on garde alors le mouvement parti de l'extrême
    /// le plus récent (baisse si le plus haut est plus récent que le plus bas), et à égalité
    /// l'extrême le plus éloigné de la clôture.
    ///
    /// Entrée : mesure.
    /// Sortie : sens unique, ou `None` si aucun seuil n'est franchi.
    pub fn sens(&self) -> Option<DirectionAlerte> {
        match (
            self.franchi(DirectionAlerte::Baisse),
            self.franchi(DirectionAlerte::Hausse),
        ) {
            (false, false) => None,
            (true, false) => Some(DirectionAlerte::Baisse),
            (false, true) => Some(DirectionAlerte::Hausse),
            (true, true) if self.age_plus_haut < self.age_plus_bas => Some(DirectionAlerte::Baisse),
            (true, true) if self.age_plus_bas < self.age_plus_haut => Some(DirectionAlerte::Hausse),
            (true, true) => Some(
                if self.plus_haut - self.cloture > self.cloture - self.plus_bas {
                    DirectionAlerte::Baisse
                } else {
                    DirectionAlerte::Hausse
                },
            ),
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
    // Extrêmes et leur ancienneté (le plus récent en cas d'égalité).
    let (mut plus_haut, mut age_plus_haut) = (f64::MIN, 0);
    let (mut plus_bas, mut age_plus_bas) = (f64::MAX, 0);
    for (age, b) in fenetre.iter().rev().enumerate() {
        if b.haut > plus_haut {
            (plus_haut, age_plus_haut) = (b.haut, age);
        }
        if b.bas < plus_bas {
            (plus_bas, age_plus_bas) = (b.bas, age);
        }
    }
    let cloture = bougies.last()?.cloture;
    Some(EcartExtreme {
        plus_haut,
        plus_bas,
        atr,
        cloture,
        baisse: cloture < plus_haut - multiplicateur * atr,
        hausse: cloture > plus_bas + multiplicateur * atr,
        age_plus_haut,
        age_plus_bas,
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
    fn un_seul_sens_quand_les_deux_seuils_sont_franchis() {
        // Montée de 10 à 40 puis rechute à 25 : loin du creux et du sommet à la fois.
        let mut clotures = vec![10.0; 15];
        clotures.extend([20.0, 30.0, 40.0, 35.0, 30.0, 25.0]);
        let ecart = calculer_ecart(&serie(&clotures), 10, 1.0).unwrap();
        assert!(ecart.baisse && ecart.hausse);
        assert!(ecart.age_plus_haut < ecart.age_plus_bas);
        assert_eq!(ecart.sens(), Some(DirectionAlerte::Baisse));
        // Symétrique : chute puis rebond, le creux est le plus récent.
        let mut clotures = vec![40.0; 15];
        clotures.extend([30.0, 20.0, 10.0, 15.0, 20.0, 25.0]);
        let ecart = calculer_ecart(&serie(&clotures), 10, 1.0).unwrap();
        assert_eq!(ecart.sens(), Some(DirectionAlerte::Hausse));
        assert_eq!(
            calculer_ecart(&serie(&[30.0; 30]), 10, 3.0).unwrap().sens(),
            None
        );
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
