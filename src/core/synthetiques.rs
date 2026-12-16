//! Paires calculées dans le moteur à partir de deux paires réelles en euros
//! (ex. ETHBTC = ETHEUR ÷ BTCEUR), bougie par bougie à la même heure d'ouverture.
//!
//! Approximation : ouverture, plus haut, plus bas et clôture sont chacun le quotient des
//! valeurs correspondantes (le vrai plus haut du rapport peut différer, les extrêmes des deux
//! paires n'étant pas simultanés) ; le plus haut et le plus bas sont ensuite élargis pour
//! encadrer l'ouverture et la clôture. Pas de volume : le critère volume est ignoré.

use crate::core::modeles::Bougie;
use std::collections::HashMap;

/// Combine deux bougies de même heure d'ouverture et de même période.
///
/// Entrées : symbole de la paire calculée, bougie du numérateur, bougie du dénominateur.
/// Sortie : bougie quotient (clôturée si les deux le sont), ou `None` si les heures ou les
/// périodes diffèrent, ou si un prix du dénominateur n'est pas strictement positif.
pub fn combiner(symbole: &str, numerateur: &Bougie, denominateur: &Bougie) -> Option<Bougie> {
    if numerateur.instant_ouverture != denominateur.instant_ouverture
        || numerateur.unite_temps != denominateur.unite_temps
    {
        return None;
    }
    let d = denominateur;
    if [d.ouverture, d.haut, d.bas, d.cloture]
        .iter()
        .any(|v| *v <= 0.0 || !v.is_finite())
    {
        return None;
    }
    let ouverture = numerateur.ouverture / d.ouverture;
    let cloture = numerateur.cloture / d.cloture;
    let haut = (numerateur.haut / d.haut).max(ouverture).max(cloture);
    let bas = (numerateur.bas / d.bas).min(ouverture).min(cloture);
    Some(Bougie {
        symbole: symbole.to_uppercase(),
        unite_temps: numerateur.unite_temps.clone(),
        instant_ouverture: numerateur.instant_ouverture,
        ouverture,
        haut,
        bas,
        cloture,
        volume: 0.0,
        cloturee: numerateur.cloturee && denominateur.cloturee,
    })
}

/// Construit l'historique d'une paire calculée à partir de ceux de ses composantes.
///
/// Entrées : symbole calculé, historiques chronologiques du numérateur et du dénominateur.
/// Sortie : bougies combinées pour chaque heure d'ouverture présente des deux côtés.
pub fn construire_historique(
    symbole: &str,
    numerateur: &[Bougie],
    denominateur: &[Bougie],
) -> Vec<Bougie> {
    let par_heure: HashMap<i64, &Bougie> = denominateur
        .iter()
        .map(|b| (b.instant_ouverture.timestamp_millis(), b))
        .collect();
    numerateur
        .iter()
        .filter_map(|n| {
            let d = par_heure.get(&n.instant_ouverture.timestamp_millis())?;
            combiner(symbole, n, d)
        })
        .collect()
}

/// Reconstruit une paire en euros par produit (ex. PAXGEUR = PAXGBTC × BTCEUR), quand la
/// plateforme ne la cote pas directement. Le volume est celui de la première paire (en unités
/// de l'actif).
///
/// Entrées : symbole à produire, bougies de l'actif contre BTC et de BTC en euros.
/// Sortie : bougies produit pour chaque heure d'ouverture commune.
pub fn reconstruire_par_produit(symbole: &str, actif: &[Bougie], pont: &[Bougie]) -> Vec<Bougie> {
    let par_heure: HashMap<i64, &Bougie> = pont
        .iter()
        .map(|b| (b.instant_ouverture.timestamp_millis(), b))
        .collect();
    actif
        .iter()
        .filter_map(|a| {
            let p = par_heure.get(&a.instant_ouverture.timestamp_millis())?;
            let ouverture = a.ouverture * p.ouverture;
            let cloture = a.cloture * p.cloture;
            Some(Bougie {
                symbole: symbole.to_uppercase(),
                unite_temps: a.unite_temps.clone(),
                instant_ouverture: a.instant_ouverture,
                ouverture,
                haut: (a.haut * p.haut).max(ouverture).max(cloture),
                bas: (a.bas * p.bas).min(ouverture).min(cloture),
                cloture,
                volume: a.volume,
                cloturee: a.cloturee && p.cloturee,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};

    fn bougie(symbole: &str, heure: i64, prix: [f64; 4], cloturee: bool) -> Bougie {
        Bougie {
            symbole: symbole.into(),
            unite_temps: "1d".into(),
            instant_ouverture: Utc.timestamp_opt(heure * 86_400, 0).unwrap(),
            ouverture: prix[0],
            haut: prix[1],
            bas: prix[2],
            cloture: prix[3],
            volume: 5.0,
            cloturee,
        }
    }

    #[test]
    fn quotient_bougie_par_bougie() {
        let eth = bougie("ETHEUR", 1, [2000.0, 2200.0, 1900.0, 2100.0], true);
        let btc = bougie("BTCEUR", 1, [40000.0, 41000.0, 39000.0, 42000.0], true);
        let r = combiner("ethbtc", &eth, &btc).unwrap();
        assert_eq!(r.symbole, "ETHBTC");
        assert_eq!(r.ouverture, 0.05);
        assert_eq!(r.cloture, 2100.0 / 42000.0);
        assert!(r.haut >= r.ouverture && r.haut >= r.cloture);
        assert!(r.bas <= r.ouverture && r.bas <= r.cloture);
        assert_eq!(r.volume, 0.0);
        assert!(r.cloturee);
    }

    #[test]
    fn refuse_heures_differentes_et_prix_nuls() {
        let a = bougie("A", 1, [1.0; 4], true);
        assert!(combiner("X", &a, &bougie("B", 2, [1.0; 4], true)).is_none());
        assert!(combiner("X", &a, &bougie("B", 1, [1.0, 1.0, 0.0, 1.0], true)).is_none());
        let ouverte = combiner("X", &a, &bougie("B", 1, [2.0; 4], false)).unwrap();
        assert!(!ouverte.cloturee);
    }

    #[test]
    fn historique_aligne_sur_les_heures_communes() {
        let num = [
            bougie("A", 1, [10.0; 4], true),
            bougie("A", 2, [12.0; 4], true),
            bougie("A", 3, [14.0; 4], true),
        ];
        let den = [
            bougie("B", 2, [2.0; 4], true),
            bougie("B", 3, [7.0; 4], true),
            bougie("B", 4, [1.0; 4], true),
        ];
        let h = construire_historique("AB", &num, &den);
        assert_eq!(
            h.iter().map(|b| b.cloture).collect::<Vec<_>>(),
            vec![6.0, 2.0]
        );
    }

    #[test]
    fn reconstruction_par_produit() {
        let paxg_btc = [bougie("PAXGBTC", 1, [0.05; 4], true)];
        let btc_eur = [bougie("BTCEUR", 1, [40000.0; 4], true)];
        let r = reconstruire_par_produit("PAXGEUR", &paxg_btc, &btc_eur);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].cloture, 2000.0);
        assert_eq!(r[0].volume, 5.0);
    }
}
