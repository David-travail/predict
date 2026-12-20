//! Simulation sortie/retour en quantité de crypto, pour comparer des jeux de réglages.
//!
//! Usage visé : l'utilisateur ne repasse jamais en euros pour de bon ; il sort à chaque
//! 🔴 retournement baissier confirmé (vers un stablecoin ou de l'or) et revient à chaque
//! 🔵 reprise confirmée. La mesure qui compte est donc la **quantité finale de crypto** :
//! 1,00 = autant qu'en gardant tout, 2,00 = deux fois plus.

use crate::config::ConfigurationStrategie;
use crate::core::detection::analyser;
use crate::core::modeles::{Bougie, DirectionAlerte, TypePaire};
use chrono::{DateTime, Utc};
use std::fmt::Write;

/// Retournements confirmés d'une série, bougie par bougie : `Some(sens)` sur la bougie où tous
/// les critères de confirmation sont réunis dans un sens différent de la dernière tendance
/// confirmée (🔴 ou 🔵), `None` ailleurs.
///
/// Entrées : bougies clôturées chronologiques (préchauffage compris), stratégie, présence d'un
/// volume et nombre de bougies analysées à chaque pas (comme l'historique du temps réel).
/// Sortie : un élément par bougie. Les signaux précoces ne sont pas calculés (inutiles ici).
pub fn retournements_confirmes(
    bougies: &[Bougie],
    strategie: &ConfigurationStrategie,
    volume_disponible: bool,
    fenetre: usize,
) -> Vec<Option<DirectionAlerte>> {
    let mut strategie = strategie.clone();
    strategie.detection.actifs = false;
    let fenetre = fenetre.max(1);
    let mut tendance: Option<DirectionAlerte> = None;
    (0..bougies.len())
        .map(|i| {
            let debut = (i + 1).saturating_sub(fenetre);
            let confirmation = analyser(&bougies[debut..=i], &strategie, volume_disponible)
                .and_then(|a| a.confirmation);
            match confirmation {
                Some(sens) if tendance != Some(sens) => {
                    tendance = Some(sens);
                    Some(sens)
                }
                _ => None,
            }
        })
        .collect()
}

/// Position de départ alignée sur le signal en vigueur : investi, sauf si la dernière
/// confirmation avant le départ est baissière.
///
/// Entrée : retournements confirmés antérieurs au départ.
/// Sortie : `true` si l'on part investi.
pub fn investi_au_depart(anterieurs: &[Option<DirectionAlerte>]) -> bool {
    anterieurs.iter().rev().find_map(|r| *r) != Some(DirectionAlerte::Baisse)
}

/// Résultat d'une simulation sur une paire.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResultatSimulation {
    /// Quantité finale de crypto ; 1,00 = autant qu'en gardant tout.
    pub quantite: f64,
    /// Plus forte baisse de la valeur du portefeuille depuis un sommet (en %, négatif), dans la
    /// monnaie de cotation de la paire (EUR, ou BTC pour une paire de rotation).
    pub creux_max: f64,
    /// Ordres passés (sorties et retours).
    pub ordres: usize,
    /// Cycles complets (une sortie puis un retour).
    pub cycles: usize,
    /// Cycles terminés avec plus de crypto qu'avant la sortie.
    pub cycles_gagnants: usize,
    /// Variation du prix sur la période (1,00 = inchangé), pour situer le résultat.
    pub variation_prix: f64,
}

/// Simule sorties et retours au prix de clôture des bougies de retournement.
///
/// Départ : 1 unité de crypto (ou sa contre-valeur si l'on part hors marché). Sortie à chaque
/// retournement baissier si l'on est investi, retour à chaque retournement haussier si l'on est
/// sorti ; chaque ordre coûte `frais_pourcent` %. Hors marché à la fin, la contre-valeur est
/// convertie au dernier prix, sans frais.
///
/// Entrées : clôtures, retournements (même longueur), frais par ordre (%) et position de départ.
/// Sortie : résultat, ou `None` sans données.
pub fn simuler(
    clotures: &[f64],
    retournements: &[Option<DirectionAlerte>],
    frais_pourcent: f64,
    investi: bool,
) -> Option<ResultatSimulation> {
    let (&premier, &dernier) = (clotures.first()?, clotures.last()?);
    if premier <= 0.0 || dernier <= 0.0 {
        return None;
    }
    let garde = 1.0 - frais_pourcent / 100.0;
    let mut investi = investi;
    let mut quantite = 1.0;
    let mut contre_valeur = if investi { 0.0 } else { premier };
    let mut quantite_avant_sortie: Option<f64> = None;
    let (mut ordres, mut cycles, mut gagnants) = (0, 0, 0);
    let (mut sommet, mut creux_max) = (0.0_f64, 0.0_f64);

    for (i, &prix) in clotures.iter().enumerate() {
        match retournements.get(i).copied().flatten() {
            Some(DirectionAlerte::Baisse) if investi => {
                quantite_avant_sortie = Some(quantite);
                contre_valeur = quantite * prix * garde;
                investi = false;
                ordres += 1;
            }
            Some(DirectionAlerte::Hausse) if !investi && prix > 0.0 => {
                quantite = contre_valeur / prix * garde;
                investi = true;
                ordres += 1;
                if let Some(avant) = quantite_avant_sortie.take() {
                    cycles += 1;
                    if quantite > avant {
                        gagnants += 1;
                    }
                }
            }
            _ => {}
        }
        let valeur = if investi {
            quantite * prix
        } else {
            contre_valeur
        };
        sommet = sommet.max(valeur);
        if sommet > 0.0 {
            creux_max = creux_max.min((valeur / sommet - 1.0) * 100.0);
        }
    }
    if !investi {
        quantite = contre_valeur / dernier;
    }
    Some(ResultatSimulation {
        quantite,
        creux_max,
        ordres,
        cycles,
        cycles_gagnants: gagnants,
        variation_prix: dernier / premier,
    })
}

/// Série d'une paire prête à simuler.
#[derive(Debug, Clone)]
pub struct SerieSimulee {
    pub symbole: String,
    pub famille: TypePaire,
    pub instants: Vec<DateTime<Utc>>,
    pub clotures: Vec<f64>,
    pub retournements: Vec<Option<DirectionAlerte>>,
    /// Indice de la première bougie rejouée (avant : préchauffage).
    pub debut: usize,
}

impl SerieSimulee {
    /// Simule la plage `[debut, fin)` d'indices, départ aligné sur le signal en vigueur.
    fn simuler_plage(&self, debut: usize, fin: usize, frais: f64) -> Option<ResultatSimulation> {
        if debut >= fin || fin > self.clotures.len() {
            return None;
        }
        simuler(
            &self.clotures[debut..fin],
            &self.retournements[debut..fin],
            frais,
            investi_au_depart(&self.retournements[..debut]),
        )
    }

    /// Indice de la première bougie rejouée ouverte à partir de `coupure`.
    fn indice_coupure(&self, coupure: DateTime<Utc>) -> usize {
        self.debut
            + self.instants[self.debut..]
                .iter()
                .take_while(|i| **i < coupure)
                .count()
    }
}

/// Jeu de réglages simulé sur toutes les paires.
#[derive(Debug, Clone)]
pub struct JeuSimule {
    pub nom: String,
    pub description: String,
    pub series: Vec<SerieSimulee>,
}

/// Moyenne géométrique de quantités (`None` si vide).
fn moyenne_geometrique(valeurs: &[f64]) -> Option<f64> {
    let positives: Vec<f64> = valeurs.iter().copied().filter(|v| *v > 0.0).collect();
    (!positives.is_empty())
        .then(|| (positives.iter().map(|v| v.ln()).sum::<f64>() / positives.len() as f64).exp())
}

/// Cellule de quantité (« – » sans résultat).
fn cellule(r: Option<ResultatSimulation>) -> String {
    r.map_or("–".into(), |r| format!("{:.2}", r.quantite))
}

/// Rédige la partie « simulation en quantité de crypto » du rapport, avec la comparaison des
/// jeux de réglages et le découpage en deux périodes.
///
/// Entrées : jeux simulés (le premier est le réglage en cours), frais par ordre (%), le premier
/// servant de référence, et début de la seconde période.
/// Sortie : texte à ajouter au rapport.
pub fn rediger(jeux: &[JeuSimule], frais: &[f64], coupure: DateTime<Utc>) -> String {
    let mut t = String::new();
    let reference = frais.first().copied().unwrap_or(0.25);
    let p1 = format!("< {}", coupure.format("%Y"));
    let p2 = format!("≥ {}", coupure.format("%Y"));
    let _ = writeln!(t, "=== Simulation sortie/retour en quantité de crypto ===");
    let _ = writeln!(
        t,
        "Sortie à chaque 🔴 retournement baissier confirmé, retour à chaque 🔵 reprise confirmée,\n\
         au prix de clôture de la bougie. Départ aligné sur le signal en vigueur (investi, sauf\n\
         si la dernière confirmation est baissière). Quantité finale : 1,00 = autant qu'en gardant\n\
         tout. Creux : plus forte baisse de la valeur du portefeuille, dans la monnaie de cotation\n\
         (EUR, ou BTC pour la rotation). Prix × : variation du prix sur la période (garder tout).\n\
         Périodes : {p1} et {p2} (chacune repart de 1,00), pour repérer le surajustement.\n"
    );

    for jeu in jeux {
        let _ = writeln!(t, "--- Jeu « {} » : {} ---", jeu.nom, jeu.description);
        let _ = write!(t, "{:<9} {:<10} {:>7}", "Paire", "Famille", "Prix ×");
        for f in frais {
            let _ = write!(t, " {:>9}", format!("Qté {f}%"));
        }
        let _ = writeln!(
            t,
            " {:>8} {:>7} {:>9} {:>8} {:>8}",
            "Creux", "Ordres", "Gagnants", p1, p2
        );
        let mut exposition = Vec::new();
        for serie in &jeu.series {
            let fin = serie.clotures.len();
            let coupe = serie.indice_coupure(coupure);
            let total = serie.simuler_plage(serie.debut, fin, reference);
            let Some(r) = total else { continue };
            if serie.famille == TypePaire::Exposition {
                exposition.push(r.quantite);
            }
            let famille = match serie.famille {
                TypePaire::Exposition => "exposition",
                TypePaire::Rotation => "rotation",
                TypePaire::Refuge => "refuge",
            };
            let _ = write!(
                t,
                "{:<9} {:<10} {:>7.2}",
                serie.symbole, famille, r.variation_prix
            );
            for f in frais {
                let _ = write!(
                    t,
                    " {:>9}",
                    cellule(serie.simuler_plage(serie.debut, fin, *f))
                );
            }
            let _ = writeln!(
                t,
                " {:>7.0}% {:>7} {:>9} {:>8} {:>8}",
                r.creux_max,
                r.ordres,
                format!("{}/{}", r.cycles_gagnants, r.cycles),
                cellule(serie.simuler_plage(serie.debut, coupe, reference)),
                cellule(serie.simuler_plage(coupe, fin, reference)),
            );
        }
        if let Some(m) = moyenne_geometrique(&exposition) {
            let _ = writeln!(
                t,
                "Moyenne géométrique des paires d'exposition (frais {reference} %) : {m:.2}"
            );
        }
        let _ = writeln!(t);
    }

    if jeux.len() > 1 {
        let _ = writeln!(
            t,
            "=== Comparaison des jeux : quantité finale (frais {reference} %), total | {p1} | {p2} ==="
        );
        let _ = write!(t, "{:<9}", "Paire");
        for jeu in jeux {
            let _ = write!(t, " {:>24}", jeu.nom);
        }
        let _ = writeln!(t);
        let mut symboles: Vec<&str> = Vec::new();
        for jeu in jeux {
            for s in &jeu.series {
                if !symboles.contains(&s.symbole.as_str()) {
                    symboles.push(&s.symbole);
                }
            }
        }
        // Par jeu : quantités d'exposition (total, P1, P2) et ordres.
        let mut moyennes: Vec<[Vec<f64>; 3]> = vec![Default::default(); jeux.len()];
        let mut ordres = vec![0usize; jeux.len()];
        for symbole in symboles {
            let _ = write!(t, "{symbole:<9}");
            for (k, jeu) in jeux.iter().enumerate() {
                let Some(serie) = jeu.series.iter().find(|s| s.symbole == symbole) else {
                    let _ = write!(t, " {:>24}", "–");
                    continue;
                };
                let fin = serie.clotures.len();
                let coupe = serie.indice_coupure(coupure);
                let r = [
                    serie.simuler_plage(serie.debut, fin, reference),
                    serie.simuler_plage(serie.debut, coupe, reference),
                    serie.simuler_plage(coupe, fin, reference),
                ];
                if serie.famille == TypePaire::Exposition {
                    for (m, x) in moyennes[k].iter_mut().zip(r) {
                        m.extend(x.map(|x| x.quantite));
                    }
                }
                ordres[k] += r[0].map_or(0, |x| x.ordres);
                let _ = write!(
                    t,
                    " {:>24}",
                    format!("{} | {} | {}", cellule(r[0]), cellule(r[1]), cellule(r[2]))
                );
            }
            let _ = writeln!(t);
        }
        let _ = write!(t, "{:<9}", "Moy. exp.");
        for m in &moyennes {
            let c =
                |v: &Vec<f64>| moyenne_geometrique(v).map_or("–".into(), |x| format!("{x:.2}"));
            let _ = write!(
                t,
                " {:>24}",
                format!("{} | {} | {}", c(&m[0]), c(&m[1]), c(&m[2]))
            );
        }
        let _ = writeln!(t);
        let _ = write!(t, "{:<9}", "Ordres");
        for o in &ordres {
            let _ = write!(t, " {o:>24}");
        }
        let _ = writeln!(t);
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::indicators::atr::tests::serie;
    use chrono::TimeZone;

    const B: Option<DirectionAlerte> = Some(DirectionAlerte::Baisse);
    const H: Option<DirectionAlerte> = Some(DirectionAlerte::Hausse);

    #[test]
    fn sortie_puis_retour_plus_bas_donne_plus_de_crypto() {
        // Sortie à 100, retour à 50 : 2 unités sans frais.
        let r = simuler(&[100.0, 80.0, 50.0, 60.0], &[None, B, H, None], 0.0, true).unwrap();
        // Sortie à 80 (pas 100) : 80 / 50 = 1,6.
        assert!((r.quantite - 1.6).abs() < 1e-9, "{r:?}");
        assert_eq!((r.ordres, r.cycles, r.cycles_gagnants), (2, 1, 1));
        assert!((r.variation_prix - 0.6).abs() < 1e-9);
        // Creux : 100 → 80 avant la sortie.
        assert!((r.creux_max + 20.0).abs() < 1e-9);
    }

    #[test]
    fn frais_et_cycle_perdant() {
        // Sortie à 100, retour à 110 : cycle perdant ; frais 1 % par ordre.
        let r = simuler(&[100.0, 110.0], &[B, H], 1.0, true).unwrap();
        let attendu = 100.0 * 0.99 / 110.0 * 0.99;
        assert!((r.quantite - attendu).abs() < 1e-9);
        assert_eq!((r.cycles, r.cycles_gagnants), (1, 0));
    }

    #[test]
    fn garder_tout_vaut_un_et_hors_marche_a_la_fin() {
        let r = simuler(&[100.0, 50.0, 200.0], &[None, None, None], 0.25, true).unwrap();
        assert_eq!(r.quantite, 1.0);
        assert_eq!(r.ordres, 0);
        // Sorti à 100, jamais revenu, prix final 200 : 0,5 unité.
        let r = simuler(&[100.0, 50.0, 200.0], &[B, None, None], 0.0, true).unwrap();
        assert!((r.quantite - 0.5).abs() < 1e-9);
        // Départ hors marché : retour à 50 = 2 unités.
        let r = simuler(&[100.0, 50.0], &[None, H], 0.0, false).unwrap();
        assert!((r.quantite - 2.0).abs() < 1e-9);
        assert!(simuler(&[], &[], 0.0, true).is_none());
        // Un retour sans sortie préalable ne fait rien.
        assert_eq!(
            simuler(&[100.0, 50.0], &[H, H], 0.0, true).unwrap().ordres,
            0
        );
    }

    #[test]
    fn position_de_depart_selon_la_derniere_confirmation() {
        assert!(investi_au_depart(&[]));
        assert!(investi_au_depart(&[B, None, H, None]));
        assert!(!investi_au_depart(&[H, B, None]));
    }

    fn strategie() -> ConfigurationStrategie {
        crate::config::ConfigurationApplication::depuis_toml(include_str!("../../config.toml"))
            .unwrap()
            .parametrages()
            .generique
    }

    #[test]
    fn retournements_sur_une_hausse_puis_une_chute() {
        let mut clotures: Vec<f64> = (0..150).map(|i| 100.0 + i as f64).collect();
        clotures.extend((1..=120).map(|i| 249.0 - 1.5 * i as f64));
        let mut s = strategie();
        s.volume.actif = false;
        let r = retournements_confirmes(&serie(&clotures), &s, true, 300);
        assert_eq!(r.len(), clotures.len());
        let evenements: Vec<DirectionAlerte> = r.iter().flatten().copied().collect();
        assert_eq!(
            evenements,
            vec![DirectionAlerte::Hausse, DirectionAlerte::Baisse],
            "{r:?}"
        );
        // La baisse est confirmée pendant la chute, pas pendant la hausse.
        let i = r.iter().position(|x| *x == B).unwrap();
        assert!(i > 150);
    }

    #[test]
    fn rapport_compare_les_jeux_et_les_periodes() {
        let jour = |i: i64| Utc.timestamp_opt(1_700_000_000 + i * 86_400, 0).unwrap();
        let clotures = vec![100.0, 100.0, 80.0, 50.0, 60.0, 70.0];
        let serie = |retournements| SerieSimulee {
            symbole: "BTCEUR".into(),
            famille: TypePaire::Exposition,
            instants: (0..6).map(jour).collect(),
            clotures: clotures.clone(),
            retournements,
            debut: 1,
        };
        let jeux = vec![
            JeuSimule {
                nom: "actuel".into(),
                description: "test".into(),
                series: vec![serie(vec![None, None, B, H, None, None])],
            },
            JeuSimule {
                nom: "ancien".into(),
                description: "test".into(),
                series: vec![serie(vec![None; 6])],
            },
        ];
        let texte = rediger(&jeux, &[0.0, 1.0], jour(4));
        assert!(texte.contains("Jeu « actuel »"), "{texte}");
        assert!(texte.contains("1.60"), "{texte}");
        assert!(texte.contains("Comparaison des jeux"), "{texte}");
        assert!(texte.contains("Moyenne géométrique"), "{texte}");
    }
}
