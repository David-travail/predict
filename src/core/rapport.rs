//! Rapport de backtest : retournements majeurs réels, délai et variation déjà subie à chaque
//! niveau d'alerte, fausses alertes, et tableau récapitulatif par paire.

use crate::core::modeles::{DirectionAlerte, TypePaire};
use crate::core::niveaux::NiveauAlerte;
use chrono::{DateTime, Utc};
use std::collections::BTreeMap;
use std::fmt::Write;

/// Mouvement minimal (en %) d'un retournement majeur et d'une alerte juste.
pub const SEUIL_RETOURNEMENT_DEFAUT: f64 = 20.0;
/// Bougies dans lesquelles ce mouvement doit survenir pour qu'une alerte soit juste.
pub const HORIZON_DEFAUT: usize = 30;

/// État d'une paire sur une bougie clôturée rejouée.
#[derive(Debug, Clone)]
pub struct PointRapport {
    pub instant: DateTime<Utc>,
    pub cloture: f64,
    /// Niveau propre de la paire et son sens.
    pub niveau: NiveauAlerte,
    pub direction: Option<DirectionAlerte>,
    /// Vigilance générale en cours.
    pub generale: Option<DirectionAlerte>,
    /// Vrai si le niveau vient d'apparaître (il serait notifié).
    pub nouveau: bool,
}

/// Points collectés pendant un rejeu, par paire.
#[derive(Debug, Clone, Default)]
pub struct CollecteRapport {
    pub paires: BTreeMap<String, Vec<PointRapport>>,
}

/// Niveau mesuré dans le rapport.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Mesure {
    Vigilance,
    Generale,
    Confirmation,
}

impl Mesure {
    const TOUTES: [Mesure; 3] = [Mesure::Vigilance, Mesure::Generale, Mesure::Confirmation];

    fn libelle(self) -> &'static str {
        match self {
            Mesure::Vigilance => "Vigilance",
            Mesure::Generale => "Vig. générale",
            Mesure::Confirmation => "Confirmation",
        }
    }

    /// Le point est-il à ce niveau (ou au-dessus pour la vigilance) dans ce sens ?
    fn atteinte(self, p: &PointRapport, sens: DirectionAlerte) -> bool {
        let propre = |n: NiveauAlerte| p.niveau == n && p.direction == Some(sens);
        match self {
            Mesure::Vigilance => propre(NiveauAlerte::Vigilance) || propre(NiveauAlerte::Confirme),
            Mesure::Generale => p.generale == Some(sens),
            Mesure::Confirmation => propre(NiveauAlerte::Confirme),
        }
    }
}

/// Extrême d'un retournement majeur.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Extreme {
    indice: usize,
    /// Sens du mouvement qui suit (baisse après un sommet).
    sens: DirectionAlerte,
}

/// Retournements majeurs (zigzag sur les clôtures) : un sommet est retenu si le prix baisse
/// ensuite d'au moins `seuil` % avant de le dépasser ; un creux, s'il monte d'au moins `seuil` %
/// avant de l'enfoncer.
fn retournements_majeurs(clotures: &[f64], seuil: f64) -> Vec<Extreme> {
    let mut extremes = Vec::new();
    if clotures.is_empty() {
        return extremes;
    }
    let x = seuil / 100.0;
    let (mut haut, mut bas) = (0, 0);
    let mut sens: Option<DirectionAlerte> = None; // sens du mouvement en cours
    for (i, &c) in clotures.iter().enumerate().skip(1) {
        match sens {
            None => {
                if c > clotures[haut] {
                    haut = i;
                }
                if c < clotures[bas] {
                    bas = i;
                }
                if c <= clotures[haut] * (1.0 - x) {
                    extremes.push(Extreme {
                        indice: haut,
                        sens: DirectionAlerte::Baisse,
                    });
                    sens = Some(DirectionAlerte::Baisse);
                    bas = i;
                } else if c >= clotures[bas] * (1.0 + x) {
                    extremes.push(Extreme {
                        indice: bas,
                        sens: DirectionAlerte::Hausse,
                    });
                    sens = Some(DirectionAlerte::Hausse);
                    haut = i;
                }
            }
            Some(DirectionAlerte::Hausse) => {
                if c > clotures[haut] {
                    haut = i;
                } else if c <= clotures[haut] * (1.0 - x) {
                    extremes.push(Extreme {
                        indice: haut,
                        sens: DirectionAlerte::Baisse,
                    });
                    sens = Some(DirectionAlerte::Baisse);
                    bas = i;
                }
            }
            Some(DirectionAlerte::Baisse) => {
                if c < clotures[bas] {
                    bas = i;
                } else if c >= clotures[bas] * (1.0 + x) {
                    extremes.push(Extreme {
                        indice: bas,
                        sens: DirectionAlerte::Hausse,
                    });
                    sens = Some(DirectionAlerte::Hausse);
                    haut = i;
                }
            }
        }
    }
    extremes
}

/// Mouvement d'au moins `seuil` % dans `sens` dans les `horizon` bougies après `i` ?
/// `None` si l'horizon dépasse la fin des données.
fn suivie_d_un_mouvement(
    clotures: &[f64],
    i: usize,
    sens: DirectionAlerte,
    seuil: f64,
    horizon: usize,
) -> Option<bool> {
    let x = seuil / 100.0;
    let fin = i + horizon;
    let suite = &clotures[i + 1..clotures.len().min(fin + 1)];
    let atteint = suite.iter().any(|&c| match sens {
        DirectionAlerte::Baisse => c <= clotures[i] * (1.0 - x),
        DirectionAlerte::Hausse => c >= clotures[i] * (1.0 + x),
    });
    if atteint {
        Some(true)
    } else if fin >= clotures.len() {
        None
    } else {
        Some(false)
    }
}

/// Bilan d'une paire.
#[derive(Debug, Default)]
struct Bilan {
    retournements: usize,
    /// Par niveau : retournements signalés, somme des délais, somme des variations subies.
    detectes: BTreeMap<Mesure, (usize, i64, f64)>,
    /// Par niveau : alertes émises, fausses alertes.
    alertes: BTreeMap<Mesure, (usize, usize)>,
}

/// Rédige le rapport d'un rejeu.
///
/// Entrées : points collectés, famille de chaque paire, description du test, seuil (%) d'un
/// retournement majeur et horizon (bougies) d'une alerte juste.
/// Sortie : texte du rapport.
pub fn rediger(
    collecte: &CollecteRapport,
    familles: &BTreeMap<String, TypePaire>,
    description: &str,
    seuil: f64,
    horizon: usize,
) -> String {
    let mut t = String::new();
    let _ = writeln!(t, "RAPPORT DE BACKTEST – alertes précoces");
    let _ = writeln!(t, "Test : {description}");
    let _ = writeln!(
        t,
        "Retournement majeur : sommet (creux) suivi d'un mouvement d'au moins {seuil} % avant un nouvel extrême."
    );
    let _ = writeln!(
        t,
        "Délai : bougies entre l'extrême et la première alerte du niveau dans le sens du mouvement,\n\
         au plus {horizon} bougies avant l'extrême (et après le précédent), jusqu'à l'extrême suivant\n\
         (négatif = alerte avant l'extrême).\n\
         Variation subie : mouvement déjà fait depuis l'extrême à la clôture de l'alerte, compté dans\n\
         le sens du retournement (positif = le prix est déjà parti, négatif = alerte en avance).\n\
         Fausse alerte : alerte non suivie d'un mouvement d'au moins {seuil} % dans les {horizon} bougies.\n"
    );

    let mut bilans: BTreeMap<String, Bilan> = BTreeMap::new();
    for (symbole, points) in &collecte.paires {
        if points.is_empty() {
            continue;
        }
        let clotures: Vec<f64> = points.iter().map(|p| p.cloture).collect();
        let extremes = retournements_majeurs(&clotures, seuil);
        let famille = familles.get(symbole).copied().unwrap_or_default();
        let bilan = bilans.entry(symbole.clone()).or_default();
        bilan.retournements = extremes.len();
        let _ = writeln!(
            t,
            "=== {symbole} ({}) : {} bougies du {} au {}, {} retournements majeurs ===",
            famille.libelle(),
            points.len(),
            points[0].instant.format("%Y-%m-%d"),
            points[points.len() - 1].instant.format("%Y-%m-%d"),
            extremes.len()
        );
        for (k, extreme) in extremes.iter().enumerate() {
            // Anticipation limitée à l'horizon : une alerte plus ancienne ne vise pas cet extrême.
            let precedent = if k == 0 {
                0
            } else {
                extremes[k - 1].indice + 1
            };
            let debut = precedent.max(extreme.indice.saturating_sub(horizon));
            let fin = extremes.get(k + 1).map_or(points.len() - 1, |e| e.indice);
            let p = &points[extreme.indice];
            let _ = write!(
                t,
                "  {} {} {:>12} :",
                p.instant.format("%Y-%m-%d"),
                if extreme.sens == DirectionAlerte::Baisse {
                    "sommet"
                } else {
                    "creux "
                },
                format!("{:.6}", p.cloture)
                    .trim_end_matches('0')
                    .trim_end_matches('.')
            );
            for mesure in Mesure::TOUTES {
                let premiere = (debut..=fin).find(|&i| mesure.atteinte(&points[i], extreme.sens));
                match premiere {
                    Some(i) => {
                        let delai = i as i64 - extreme.indice as i64;
                        // Part du mouvement déjà faite à l'alerte, comptée dans son sens.
                        let ecart = (points[i].cloture / p.cloture - 1.0) * 100.0;
                        let variation = match extreme.sens {
                            DirectionAlerte::Baisse => -ecart,
                            DirectionAlerte::Hausse => ecart,
                        };
                        let _ =
                            write!(t, "  {} {delai:+} b. ({variation:+.1} %)", mesure.libelle());
                        let d = bilan.detectes.entry(mesure).or_default();
                        d.0 += 1;
                        d.1 += delai;
                        d.2 += variation;
                    }
                    None => {
                        let _ = write!(t, "  {} –", mesure.libelle());
                    }
                }
            }
            let _ = writeln!(t);
        }

        // Fausses alertes : chaque apparition d'un niveau.
        for (i, point) in points.iter().enumerate() {
            let precedent = i.checked_sub(1).map(|j| &points[j]);
            for mesure in Mesure::TOUTES {
                for sens in [DirectionAlerte::Baisse, DirectionAlerte::Hausse] {
                    let apparition = mesure.atteinte(point, sens)
                        && precedent.is_none_or(|q| !mesure.atteinte(q, sens))
                        && (mesure == Mesure::Generale || point.nouveau);
                    if !apparition {
                        continue;
                    }
                    if let Some(juste) = suivie_d_un_mouvement(&clotures, i, sens, seuil, horizon) {
                        let a = bilan.alertes.entry(mesure).or_default();
                        a.0 += 1;
                        if !juste {
                            a.1 += 1;
                        }
                    }
                }
            }
        }
        let _ = writeln!(t);
    }

    let _ = writeln!(t, "=== Récapitulatif ===");
    let _ = writeln!(
        t,
        "{:<9} {:>5}  {:<36}  {:<36}  {:<36}",
        "Paire", "Ret.", "Vigilance", "Vig. générale", "Confirmation"
    );
    let _ = writeln!(
        t,
        "{:<9} {:>5}  {:<36}  {:<36}  {:<36}",
        "",
        "",
        "détect. délai var. | alertes fausses",
        "détect. délai var. | alertes fausses",
        "détect. délai var. | alertes fausses"
    );
    for (symbole, bilan) in &bilans {
        let _ = write!(t, "{symbole:<9} {:>5}", bilan.retournements);
        for mesure in Mesure::TOUTES {
            let (n, delais, variations) = bilan.detectes.get(&mesure).copied().unwrap_or_default();
            let (alertes, fausses) = bilan.alertes.get(&mesure).copied().unwrap_or_default();
            let moyenne = |somme: f64| {
                if n == 0 {
                    "–".to_string()
                } else {
                    format!("{:+.1}", somme / n as f64)
                }
            };
            let cellule = format!(
                "{n}/{} {:>6} {:>6}% | {alertes} {fausses}",
                bilan.retournements,
                moyenne(delais as f64),
                moyenne(variations)
            );
            let _ = write!(t, "  {cellule:<36}");
        }
        let _ = writeln!(t);
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn zigzag_retient_les_mouvements_d_au_moins_x_pourcent() {
        // Monte à 150, baisse à 100 (−33 %), remonte à 130 (+30 %), baisse de 10 % seulement.
        let c = [100.0, 120.0, 150.0, 130.0, 100.0, 115.0, 130.0, 117.0];
        let e = retournements_majeurs(&c, 20.0);
        assert_eq!(
            e,
            vec![
                Extreme {
                    indice: 0,
                    sens: DirectionAlerte::Hausse
                },
                Extreme {
                    indice: 2,
                    sens: DirectionAlerte::Baisse
                },
                Extreme {
                    indice: 4,
                    sens: DirectionAlerte::Hausse
                },
            ]
        );
        assert!(retournements_majeurs(&[100.0, 105.0, 98.0], 20.0).is_empty());
    }

    #[test]
    fn alerte_juste_fausse_ou_non_evaluable() {
        let c = [100.0, 95.0, 90.0, 79.0, 85.0];
        assert_eq!(
            suivie_d_un_mouvement(&c, 0, DirectionAlerte::Baisse, 20.0, 3),
            Some(true)
        );
        assert_eq!(
            suivie_d_un_mouvement(&c, 0, DirectionAlerte::Baisse, 20.0, 2),
            Some(false)
        );
        assert_eq!(
            suivie_d_un_mouvement(&c, 3, DirectionAlerte::Hausse, 20.0, 5),
            None
        );
    }

    #[test]
    fn rapport_mesure_delai_et_variation() {
        let clotures = [100.0, 120.0, 150.0, 140.0, 120.0, 100.0, 90.0];
        let points: Vec<PointRapport> = clotures
            .iter()
            .enumerate()
            .map(|(i, &c)| PointRapport {
                instant: Utc.timestamp_opt(i as i64 * 86_400, 0).unwrap(),
                cloture: c,
                niveau: if i == 3 {
                    NiveauAlerte::Vigilance
                } else {
                    NiveauAlerte::Calme
                },
                direction: (i == 3).then_some(DirectionAlerte::Baisse),
                generale: None,
                nouveau: i == 3,
            })
            .collect();
        let mut collecte = CollecteRapport::default();
        collecte.paires.insert("BTCEUR".into(), points);
        let texte = rediger(&collecte, &BTreeMap::new(), "test", 20.0, 3);
        assert!(texte.contains("sommet"), "{texte}");
        assert!(texte.contains("Vigilance +1 b. (+6.7 %)"), "{texte}");
        assert!(texte.contains("BTCEUR"));
    }
}
