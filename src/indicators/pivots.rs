//! Pivots : plus hauts et plus bas locaux, confirmés après `fenetre` bougies.

use crate::core::modeles::Bougie;

/// Nature d'un pivot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TypePivot {
    Haut,
    Bas,
}

/// Plus haut (sur les hauts) ou plus bas (sur les bas) local confirmé.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pivot {
    pub indice: usize,
    pub prix: f64,
    pub nature: TypePivot,
}

/// Détecte les pivots d'une série de bougies.
///
/// Un plus haut pivot en `i` a un haut strictement supérieur aux `fenetre` bougies précédentes
/// et supérieur ou égal aux `fenetre` suivantes (plus bas : symétrique sur les bas). Il n'est
/// confirmé qu'une fois ces `fenetre` bougies suivantes clôturées : aucun pivot n'est donc
/// rapporté sur les `fenetre` dernières bougies, ce qui évite tout biais d'anticipation.
///
/// Entrées : bougies chronologiques et fenêtre (> 0).
/// Sortie : pivots confirmés, dans l'ordre chronologique.
pub fn detecter_pivots(bougies: &[Bougie], fenetre: usize) -> Vec<Pivot> {
    let mut pivots = Vec::new();
    if fenetre == 0 || bougies.len() < 2 * fenetre + 1 {
        return pivots;
    }
    for i in fenetre..bougies.len() - fenetre {
        let avant = &bougies[i - fenetre..i];
        let apres = &bougies[i + 1..=i + fenetre];
        let b = &bougies[i];
        if avant.iter().all(|x| b.haut > x.haut) && apres.iter().all(|x| b.haut >= x.haut) {
            pivots.push(Pivot {
                indice: i,
                prix: b.haut,
                nature: TypePivot::Haut,
            });
        }
        if avant.iter().all(|x| b.bas < x.bas) && apres.iter().all(|x| b.bas <= x.bas) {
            pivots.push(Pivot {
                indice: i,
                prix: b.bas,
                nature: TypePivot::Bas,
            });
        }
    }
    pivots
}

/// Les deux derniers pivots d'une nature, du plus ancien au plus récent.
///
/// Entrées : pivots chronologiques et nature recherchée.
/// Sortie : `(avant-dernier, dernier)` ; chacun `None` s'il n'existe pas.
pub fn deux_derniers(pivots: &[Pivot], nature: TypePivot) -> (Option<Pivot>, Option<Pivot>) {
    let mut iter = pivots.iter().rev().filter(|p| p.nature == nature);
    let dernier = iter.next().copied();
    let avant_dernier = iter.next().copied();
    (avant_dernier, dernier)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::indicators::atr::tests::serie;

    #[test]
    fn trouve_sommet_et_creux_confirmes() {
        // Sommet à l'indice 5 (20), creux à l'indice 10 (5).
        let clotures = [
            10.0, 12.0, 14.0, 16.0, 18.0, 20.0, 17.0, 14.0, 11.0, 8.0, 5.0, 7.0, 9.0, 11.0, 13.0,
            15.0,
        ];
        let pivots = detecter_pivots(&serie(&clotures), 3);
        assert_eq!(
            pivots,
            vec![
                Pivot {
                    indice: 5,
                    prix: 21.0,
                    nature: TypePivot::Haut
                },
                Pivot {
                    indice: 10,
                    prix: 4.0,
                    nature: TypePivot::Bas
                },
            ]
        );
    }

    #[test]
    fn pas_de_pivot_non_confirme() {
        // Le sommet est sur l'avant-dernière bougie : les 3 bougies suivantes manquent.
        let clotures = [10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 14.0];
        assert!(detecter_pivots(&serie(&clotures), 3).is_empty());
    }

    #[test]
    fn plateau_ne_donne_qu_un_pivot() {
        let clotures = [1.0, 2.0, 3.0, 5.0, 5.0, 3.0, 2.0, 1.0, 0.5];
        let hauts: Vec<_> = detecter_pivots(&serie(&clotures), 2)
            .into_iter()
            .filter(|p| p.nature == TypePivot::Haut)
            .collect();
        assert_eq!(hauts.len(), 1);
        assert_eq!(hauts[0].indice, 3);
    }

    #[test]
    fn deux_derniers_par_nature() {
        let clotures = [1.0, 5.0, 1.0, 6.0, 1.0, 4.0, 1.0];
        let pivots = detecter_pivots(&serie(&clotures), 1);
        let (avant, dernier) = deux_derniers(&pivots, TypePivot::Haut);
        assert_eq!(avant.unwrap().indice, 3);
        assert_eq!(dernier.unwrap().indice, 5);
        assert!(detecter_pivots(&serie(&[1.0, 2.0]), 0).is_empty());
    }
}
