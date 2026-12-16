//! Niveaux d'alerte : de 🟢 Calme à 🔴 Retournement confirmé, par paire puis pour le marché
//! entier (🟠 Vigilance générale), avec l'anti-répétition des notifications.

use crate::core::detection::SignalDetection;
use crate::core::modeles::{DirectionAlerte, TypePaire};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

/// Bougies pendant lesquelles un niveau doit avoir disparu avant d'être notifié de nouveau.
pub const BOUGIES_REARMEMENT: u64 = 3;

/// Niveau d'alerte d'une paire ; son sens est donné à part (`DirectionAlerte`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize,
)]
pub enum NiveauAlerte {
    /// Aucun signal.
    #[default]
    Calme,
    /// Un seul signal précoce : on regarde, on ne bouge pas (IHM seulement).
    Observation,
    /// Plusieurs signaux précoces concordants, opposés à la dernière tendance confirmée.
    Vigilance,
    /// Assez de paires en vigilance dans le même sens : le marché entier bascule.
    VigilanceGenerale,
    /// Tous les critères de confirmation réunis dans le nouveau sens (bougie du retournement).
    Confirme,
}

impl NiveauAlerte {
    /// Icône du niveau ; les niveaux dans le sens de la hausse (reprise) sont en bleu.
    pub fn icone(self, direction: Option<DirectionAlerte>) -> &'static str {
        let hausse = direction == Some(DirectionAlerte::Hausse);
        match self {
            NiveauAlerte::Calme => "🟢",
            NiveauAlerte::Observation => "👀",
            NiveauAlerte::Vigilance if hausse => "🔵",
            NiveauAlerte::Vigilance => "⚠️",
            NiveauAlerte::VigilanceGenerale => "🟠",
            NiveauAlerte::Confirme if hausse => "🔵",
            NiveauAlerte::Confirme => "🔴",
        }
    }

    /// Libellé du niveau dans son sens (ex. « Vigilance baisse », « Reprise confirmée »).
    pub fn libelle(self, direction: Option<DirectionAlerte>) -> String {
        let sens = direction.map_or("", DirectionAlerte::libelle);
        match (self, direction) {
            (NiveauAlerte::Calme, _) => "Calme".into(),
            (NiveauAlerte::Observation, _) => format!("Observation {sens}"),
            (NiveauAlerte::Vigilance, Some(DirectionAlerte::Hausse)) => "Reprise possible".into(),
            (NiveauAlerte::Vigilance, _) => "Vigilance baisse".into(),
            (NiveauAlerte::VigilanceGenerale, _) => format!("Vigilance générale {sens}"),
            (NiveauAlerte::Confirme, Some(DirectionAlerte::Hausse)) => "Reprise confirmée".into(),
            (NiveauAlerte::Confirme, _) => "Retournement baissier confirmé".into(),
        }
    }
}

/// Niveau d'une paire et son sens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NiveauPaire {
    pub niveau: NiveauAlerte,
    pub direction: Option<DirectionAlerte>,
}

/// Mémoire de l'anti-répétition : dernière bougie où chaque (niveau, sens) était actif.
#[derive(Debug, Clone, Default)]
struct AntiRepetition {
    vus: HashMap<(NiveauAlerte, DirectionAlerte), u64>,
}

impl AntiRepetition {
    /// Note le niveau courant et indique s'il faut le notifier : il est nouveau, ou absent
    /// depuis plus de `BOUGIES_REARMEMENT` bougies.
    fn noter(&mut self, bougie: u64, cle: Option<(NiveauAlerte, DirectionAlerte)>) -> bool {
        let Some(cle) = cle else { return false };
        let nouveau = self
            .vus
            .get(&cle)
            .is_none_or(|&derniere| bougie.saturating_sub(derniere) > BOUGIES_REARMEMENT);
        self.vus.insert(cle, bougie);
        nouveau
    }
}

/// État des alertes d'une paire.
#[derive(Debug, Clone, Default)]
pub struct EtatPaire {
    /// Dernier sens dans lequel tous les critères de confirmation ont été réunis.
    pub tendance_confirmee: Option<DirectionAlerte>,
    /// Niveau propre à la paire (hors vigilance générale).
    pub courant: NiveauPaire,
    /// Bougies clôturées évaluées.
    bougies: u64,
    /// Bougie du dernier retournement confirmé.
    bougie_confirmation: Option<u64>,
    anti_repetition: AntiRepetition,
}

impl EtatPaire {
    /// Évalue le niveau d'une bougie clôturée.
    ///
    /// - 🔴/🔵 Confirmé : la confirmation est réunie dans un sens différent de la dernière
    ///   tendance confirmée (retournement) ;
    /// - ⚠️/🔵 Vigilance : au moins `min_signaux` signaux précoces opposés à la dernière
    ///   tendance confirmée (sans tendance connue : le sens le plus représenté) ;
    /// - 👀 Observation : au moins un tel signal ;
    /// - 🟢 Calme sinon.
    ///
    /// Entrées : sens de la confirmation sur la bougie, signaux précoces actifs et nombre
    /// minimal de signaux concordants.
    /// Sortie : niveau de la paire et `true` s'il doit être notifié (anti-répétition).
    pub fn evaluer(
        &mut self,
        confirmation: Option<DirectionAlerte>,
        signaux: &[SignalDetection],
        min_signaux: usize,
    ) -> (NiveauPaire, bool) {
        self.bougies += 1;
        let niveau = match confirmation {
            Some(sens) if self.tendance_confirmee != Some(sens) => {
                self.tendance_confirmee = Some(sens);
                self.bougie_confirmation = Some(self.bougies);
                NiveauPaire {
                    niveau: NiveauAlerte::Confirme,
                    direction: Some(sens),
                }
            }
            _ => self.niveau_precoce(signaux, min_signaux.max(1)),
        };
        self.courant = niveau;
        let notifiable = matches!(
            niveau.niveau,
            NiveauAlerte::Vigilance | NiveauAlerte::Confirme
        );
        let cle = niveau
            .direction
            .filter(|_| notifiable)
            .map(|d| (niveau.niveau, d));
        let a_notifier = self.anti_repetition.noter(self.bougies, cle);
        (niveau, a_notifier)
    }

    fn niveau_precoce(&self, signaux: &[SignalDetection], min_signaux: usize) -> NiveauPaire {
        let compter = |d: DirectionAlerte| signaux.iter().filter(|s| s.direction == d).count();
        let (baisse, hausse) = (
            compter(DirectionAlerte::Baisse),
            compter(DirectionAlerte::Hausse),
        );
        let sens = match self.tendance_confirmee {
            Some(tendance) => Some(tendance.opposee()),
            None if baisse > hausse => Some(DirectionAlerte::Baisse),
            None if hausse > baisse => Some(DirectionAlerte::Hausse),
            None => None,
        };
        let Some(sens) = sens else {
            return NiveauPaire::default();
        };
        let nombre = compter(sens);
        let niveau = if nombre >= min_signaux {
            NiveauAlerte::Vigilance
        } else if nombre >= 1 {
            NiveauAlerte::Observation
        } else {
            return NiveauPaire::default();
        };
        NiveauPaire {
            niveau,
            direction: Some(sens),
        }
    }

    /// Indique si la paire est en alerte dans un sens : vigilance en cours, ou retournement
    /// confirmé il y a au plus `recence` bougies.
    pub fn en_alerte(&self, sens: DirectionAlerte, recence: u64) -> bool {
        let vigilance =
            self.courant.niveau == NiveauAlerte::Vigilance && self.courant.direction == Some(sens);
        let confirmation_recente = self.tendance_confirmee == Some(sens)
            && self
                .bougie_confirmation
                .is_some_and(|b| self.bougies.saturating_sub(b) <= recence);
        vigilance || confirmation_recente
    }
}

/// État des alertes de toutes les paires et vigilance générale.
#[derive(Debug, Clone, Default)]
pub struct EtatAlertes {
    pub paires: BTreeMap<String, EtatPaire>,
    /// Sens de la vigilance générale en cours.
    pub generale: Option<DirectionAlerte>,
    evaluations_generales: u64,
    anti_repetition_generale: AntiRepetition,
}

impl EtatAlertes {
    /// État d'une paire (créé au besoin).
    pub fn paire(&mut self, symbole: &str) -> &mut EtatPaire {
        self.paires.entry(symbole.to_uppercase()).or_default()
    }

    /// Recalcule la vigilance générale après une bougie clôturée.
    ///
    /// Vigilance générale dans un sens : au moins `min_paires_diffusion` paires d'exposition
    /// en alerte dans ce sens (borné à leur nombre), ou toutes les paires de rotation en alerte
    /// à la baisse (les altcoins faiblissent tous face au BTC). La baisse l'emporte.
    ///
    /// Entrées : famille de chaque paire suivie, seuil de diffusion et récence d'un
    /// retournement confirmé pris en compte (en bougies).
    /// Sortie : sens de la vigilance générale et `true` s'il faut la notifier.
    pub fn evaluer_generale(
        &mut self,
        types: &BTreeMap<String, TypePaire>,
        min_paires_diffusion: usize,
        recence: u64,
    ) -> (Option<DirectionAlerte>, bool) {
        let en_alerte = |famille: TypePaire, sens: DirectionAlerte| {
            let symboles: Vec<&String> = types
                .iter()
                .filter(|(_, t)| **t == famille)
                .map(|(s, _)| s)
                .collect();
            let nombre = symboles
                .iter()
                .filter_map(|s| self.paires.get(*s))
                .filter(|p| p.en_alerte(sens, recence))
                .count();
            (nombre, symboles.len())
        };
        let diffusion = |sens| {
            let (nombre, total) = en_alerte(TypePaire::Exposition, sens);
            total > 0 && nombre >= min_paires_diffusion.max(1).min(total)
        };
        let (rotation_baisse, total_rotation) =
            en_alerte(TypePaire::Rotation, DirectionAlerte::Baisse);
        let generale = if diffusion(DirectionAlerte::Baisse)
            || (total_rotation > 0 && rotation_baisse == total_rotation)
        {
            Some(DirectionAlerte::Baisse)
        } else if diffusion(DirectionAlerte::Hausse) {
            Some(DirectionAlerte::Hausse)
        } else {
            None
        };
        self.evaluations_generales += 1;
        self.generale = generale;
        let a_notifier = self.anti_repetition_generale.noter(
            self.evaluations_generales,
            generale.map(|d| (NiveauAlerte::VigilanceGenerale, d)),
        );
        (generale, a_notifier)
    }

    /// Niveau affiché d'une paire : son niveau propre, relevé en vigilance générale si la
    /// paire y participe.
    pub fn niveau_affiche(&self, symbole: &str, recence: u64) -> NiveauPaire {
        let Some(etat) = self.paires.get(&symbole.to_uppercase()) else {
            return NiveauPaire::default();
        };
        match self.generale {
            Some(sens)
                if etat.courant.niveau != NiveauAlerte::Confirme
                    && etat.en_alerte(sens, recence) =>
            {
                NiveauPaire {
                    niveau: NiveauAlerte::VigilanceGenerale,
                    direction: Some(sens),
                }
            }
            _ => etat.courant,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::detection::SignalPrecoce;

    const BAISSE: DirectionAlerte = DirectionAlerte::Baisse;
    const HAUSSE: DirectionAlerte = DirectionAlerte::Hausse;

    fn signaux(n: usize, direction: DirectionAlerte) -> Vec<SignalDetection> {
        SignalPrecoce::TOUS
            .iter()
            .take(n)
            .map(|&signal| SignalDetection { signal, direction })
            .collect()
    }

    #[test]
    fn monte_de_l_observation_a_la_confirmation() {
        let mut etat = EtatPaire::default();
        // Hausse confirmée de départ.
        let (n, notifier) = etat.evaluer(Some(HAUSSE), &[], 2);
        assert_eq!(n.niveau, NiveauAlerte::Confirme);
        assert!(notifier);
        // Toujours haussier : rien.
        assert_eq!(
            etat.evaluer(Some(HAUSSE), &[], 2).0.niveau,
            NiveauAlerte::Calme
        );
        // Un signal baissier : observation, pas de notification.
        let (n, notifier) = etat.evaluer(Some(HAUSSE), &signaux(1, BAISSE), 2);
        assert_eq!(
            (n.niveau, n.direction),
            (NiveauAlerte::Observation, Some(BAISSE))
        );
        assert!(!notifier);
        // Deux signaux baissiers : vigilance notifiée une fois.
        assert!(etat.evaluer(None, &signaux(2, BAISSE), 2).1);
        let (n, notifier) = etat.evaluer(None, &signaux(3, BAISSE), 2);
        assert_eq!(n.niveau, NiveauAlerte::Vigilance);
        assert!(!notifier, "pas de répétition");
        // Confirmation baissière.
        let (n, notifier) = etat.evaluer(Some(BAISSE), &signaux(3, BAISSE), 2);
        assert_eq!(
            (n.niveau, n.direction),
            (NiveauAlerte::Confirme, Some(BAISSE))
        );
        assert!(notifier);
        // Les signaux baissiers vont maintenant dans le sens de la tendance : calme.
        assert_eq!(
            etat.evaluer(Some(BAISSE), &signaux(3, BAISSE), 2).0.niveau,
            NiveauAlerte::Calme
        );
    }

    #[test]
    fn signaux_dans_le_sens_de_la_tendance_ignores_et_reprise() {
        let mut etat = EtatPaire::default();
        etat.evaluer(Some(BAISSE), &[], 2);
        assert_eq!(
            etat.evaluer(None, &signaux(4, BAISSE), 2).0.niveau,
            NiveauAlerte::Calme
        );
        let (n, notifier) = etat.evaluer(None, &signaux(2, HAUSSE), 2);
        assert_eq!(
            (n.niveau, n.direction),
            (NiveauAlerte::Vigilance, Some(HAUSSE))
        );
        assert_eq!(n.niveau.icone(n.direction), "🔵");
        assert!(notifier);
    }

    #[test]
    fn rearmement_apres_plusieurs_bougies_sans_signal() {
        let mut etat = EtatPaire::default();
        etat.evaluer(Some(HAUSSE), &[], 2);
        assert!(etat.evaluer(None, &signaux(2, BAISSE), 2).1);
        // Disparaît une bougie puis revient : pas de nouvelle notification.
        etat.evaluer(None, &[], 2);
        assert!(!etat.evaluer(None, &signaux(2, BAISSE), 2).1);
        // Disparaît plus longtemps : réarmée.
        for _ in 0..=BOUGIES_REARMEMENT {
            etat.evaluer(None, &[], 2);
        }
        assert!(etat.evaluer(None, &signaux(2, BAISSE), 2).1);
    }

    #[test]
    fn sans_tendance_connue_le_sens_majoritaire() {
        let mut etat = EtatPaire::default();
        let mut s = signaux(2, BAISSE);
        s.extend(signaux(1, HAUSSE));
        let (n, _) = etat.evaluer(None, &s, 2);
        assert_eq!(
            (n.niveau, n.direction),
            (NiveauAlerte::Vigilance, Some(BAISSE))
        );
        let egalite = [signaux(1, BAISSE), signaux(1, HAUSSE)].concat();
        assert_eq!(
            etat.evaluer(None, &egalite, 2).0.niveau,
            NiveauAlerte::Calme
        );
    }

    fn types(exposition: &[&str], rotation: &[&str]) -> BTreeMap<String, TypePaire> {
        exposition
            .iter()
            .map(|s| (s.to_string(), TypePaire::Exposition))
            .chain(
                rotation
                    .iter()
                    .map(|s| (s.to_string(), TypePaire::Rotation)),
            )
            .collect()
    }

    fn mettre_en_vigilance(alertes: &mut EtatAlertes, symbole: &str, sens: DirectionAlerte) {
        let etat = alertes.paire(symbole);
        etat.evaluer(Some(sens.opposee()), &[], 2);
        etat.evaluer(None, &signaux(2, sens), 2);
    }

    #[test]
    fn vigilance_generale_par_diffusion_et_par_rotation() {
        let familles = types(
            &["BTCEUR", "ETHEUR", "SOLEUR", "XRPEUR"],
            &["ETHBTC", "SOLBTC"],
        );
        let mut alertes = EtatAlertes::default();
        mettre_en_vigilance(&mut alertes, "BTCEUR", BAISSE);
        mettre_en_vigilance(&mut alertes, "ETHEUR", BAISSE);
        assert_eq!(alertes.evaluer_generale(&familles, 3, 10), (None, false));
        mettre_en_vigilance(&mut alertes, "SOLEUR", BAISSE);
        assert_eq!(
            alertes.evaluer_generale(&familles, 3, 10),
            (Some(BAISSE), true)
        );
        assert_eq!(
            alertes.evaluer_generale(&familles, 3, 10),
            (Some(BAISSE), false)
        );
        assert_eq!(
            alertes.niveau_affiche("ETHEUR", 10).niveau,
            NiveauAlerte::VigilanceGenerale
        );
        assert_eq!(
            alertes.niveau_affiche("XRPEUR", 10).niveau,
            NiveauAlerte::Calme
        );

        let mut rotation = EtatAlertes::default();
        mettre_en_vigilance(&mut rotation, "ETHBTC", BAISSE);
        assert_eq!(rotation.evaluer_generale(&familles, 3, 10).0, None);
        mettre_en_vigilance(&mut rotation, "SOLBTC", BAISSE);
        assert_eq!(rotation.evaluer_generale(&familles, 3, 10).0, Some(BAISSE));
    }

    #[test]
    fn diffusion_bornee_au_nombre_de_paires_et_confirmation_recente() {
        let familles = types(&["BTCEUR", "ETHEUR"], &[]);
        let mut alertes = EtatAlertes::default();
        alertes.paire("BTCEUR").evaluer(Some(HAUSSE), &[], 2);
        alertes.paire("ETHEUR").evaluer(Some(HAUSSE), &[], 2);
        // Deux paires sur deux confirmées à la hausse (seuil 3 borné à 2).
        assert_eq!(alertes.evaluer_generale(&familles, 3, 10).0, Some(HAUSSE));
        // La confirmation vieillit au-delà de la récence.
        for _ in 0..12 {
            alertes.paire("BTCEUR").evaluer(Some(HAUSSE), &[], 2);
        }
        assert_eq!(alertes.evaluer_generale(&familles, 3, 10).0, None);
    }
}
