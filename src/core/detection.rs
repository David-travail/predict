//! Analyse complète d'une bougie : indicateurs de confirmation (EMA, Supertrend, ADX, volume)
//! et signaux de détection précoce (structure, écart extrême, divergence RSI, croisement DI).

use crate::config::{ConfigurationStrategie, ModeAdx};
use crate::core::modeles::{AnalyseTechnique, Bougie, DirectionAlerte, Tendance};
use crate::core::scoring::calculer_score;
use crate::indicators::adx::{MesureAdx, calculer_adx_detaille};
use crate::indicators::divergence::detecter_divergence;
use crate::indicators::ecart_extreme::calculer_ecart;
use crate::indicators::ema::calculer_ema;
use crate::indicators::rsi::calculer_rsi;
use crate::indicators::structure::detecter_cassure;
use crate::indicators::supertrend::supertrend_haussier;
use crate::indicators::volume::{calculer_sma, valider_cassure_volume};
use serde::{Deserialize, Serialize};

/// Signal de détection précoce.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SignalPrecoce {
    /// Clôture au-delà du dernier pivot opposé.
    Structure,
    /// Clôture à plus de k × ATR de l'extrême des N dernières bougies.
    EcartExtreme,
    /// Divergence entre le prix et le RSI sur les deux derniers pivots.
    Divergence,
    /// Croisement récent de DI+ et DI−.
    CroisementDi,
}

impl SignalPrecoce {
    pub const TOUS: [SignalPrecoce; 4] = [
        SignalPrecoce::Structure,
        SignalPrecoce::EcartExtreme,
        SignalPrecoce::Divergence,
        SignalPrecoce::CroisementDi,
    ];

    /// Libellé court.
    pub fn libelle(self) -> &'static str {
        match self {
            SignalPrecoce::Structure => "Cassure de structure",
            SignalPrecoce::EcartExtreme => "Écart extrême",
            SignalPrecoce::Divergence => "Divergence RSI",
            SignalPrecoce::CroisementDi => "Croisement DI",
        }
    }
}

/// Signal de détection actif, avec son sens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SignalDetection {
    pub signal: SignalPrecoce,
    pub direction: DirectionAlerte,
}

/// Résultat de l'analyse d'une bougie.
#[derive(Debug, Clone)]
pub struct AnalyseBougie {
    pub tendance: Tendance,
    pub adx: Option<MesureAdx>,
    /// Critère ADX satisfait selon `adx_mode` (dans le sens de la tendance pour `di`).
    pub adx_valide: bool,
    pub volume_valide: bool,
    pub ratio_volume: f64,
    pub score: u8,
    pub est_alerte: bool,
    pub rsi: Option<f64>,
    pub signaux: Vec<SignalDetection>,
    /// Sens dans lequel tous les critères de confirmation sont réunis sur cette bougie.
    pub confirmation: Option<DirectionAlerte>,
}

/// Tendance de fond : EMA, confirmée par le Supertrend s'il est activé.
///
/// Entrées : historique (bougie analysée comprise), bougie analysée et stratégie.
/// Sortie : haussière, baissière, ou neutre si les critères ne s'accordent pas.
pub fn calculer_tendance(
    historique: &[Bougie],
    bougie: &Bougie,
    strategie: &ConfigurationStrategie,
) -> Tendance {
    let prix: Vec<f64> = historique.iter().map(|b| b.cloture).collect();
    let dernier_ema = calculer_ema(&prix, strategie.filtre_macro.periode_ema as usize)
        .and_then(|emas| emas.last().copied());
    // Avec Supertrend activé, il doit confirmer le sens donné par l'EMA ; sans donnée, pas de tendance.
    let supertrend = if strategie.filtre_macro.utiliser_supertrend {
        supertrend_haussier(
            historique,
            strategie.filtre_macro.periode_supertrend as usize,
            strategie.filtre_macro.multiplicateur_supertrend,
        )
    } else {
        None
    };
    let confirme = |haussier: bool| {
        !strategie.filtre_macro.utiliser_supertrend || supertrend == Some(haussier)
    };
    match dernier_ema {
        Some(ema) if bougie.cloture > ema && confirme(true) => Tendance::Haussiere,
        Some(ema) if bougie.cloture < ema && confirme(false) => Tendance::Baissiere,
        _ => Tendance::Neutre,
    }
}

/// Critère ADX selon le mode choisi.
///
/// Entrées : mode, mesures ADX, seuil et tendance de fond.
/// Sortie : `seuil` : ADX ≥ seuil ; `di` : DI dominant dans le sens de la tendance ;
/// `pente` : ADX en hausse sur 3 bougies.
pub fn critere_adx(
    mode: ModeAdx,
    mesure: Option<&MesureAdx>,
    seuil: f64,
    tendance: Tendance,
) -> bool {
    let Some(m) = mesure else { return false };
    match mode {
        ModeAdx::Seuil => m.adx >= seuil,
        ModeAdx::Di => match tendance {
            Tendance::Haussiere => m.di_plus > m.di_moins,
            Tendance::Baissiere => m.di_moins > m.di_plus,
            Tendance::Neutre => false,
        },
        ModeAdx::Pente => m.adx_en_hausse,
    }
}

/// Signaux de détection précoce actifs sur la dernière bougie de `serie`.
///
/// Entrées : bougies (dernière = bougie analysée), stratégie et mesures ADX déjà calculées.
/// Sortie : signaux actifs ; vide si les signaux précoces sont désactivés.
pub fn signaux_precoces(
    serie: &[Bougie],
    strategie: &ConfigurationStrategie,
    adx: Option<&MesureAdx>,
) -> Vec<SignalDetection> {
    let d = &strategie.detection;
    let mut signaux = Vec::new();
    if !d.actifs {
        return signaux;
    }
    let mut ajouter = |signal, direction| signaux.push(SignalDetection { signal, direction });
    if let Some(cassure) = detecter_cassure(serie, d.fenetre_pivot as usize) {
        ajouter(SignalPrecoce::Structure, cassure.direction);
    }
    // Un seul sens par bougie : celui du mouvement parti de l'extrême le plus récent.
    if let Some(sens) = calculer_ecart(serie, d.periode_ecart as usize, d.multiplicateur_ecart)
        .and_then(|ecart| ecart.sens())
    {
        ajouter(SignalPrecoce::EcartExtreme, sens);
    }
    if let Some(divergence) = detecter_divergence(
        serie,
        d.periode_rsi as usize,
        d.fenetre_pivot as usize,
        d.validite as usize,
    ) {
        ajouter(SignalPrecoce::Divergence, divergence.direction);
    }
    if let Some((direction, age)) = adx.and_then(|m| m.croisement)
        && age <= d.validite as usize
    {
        ajouter(SignalPrecoce::CroisementDi, direction);
    }
    signaux
}

/// Analyse la dernière bougie de `serie`.
///
/// Entrées : bougies (dernière = bougie analysée), stratégie de la paire et présence d'un
/// volume (une paire calculée n'en a pas : le critère volume est alors ignoré).
/// Sortie : tendance, critères de confirmation, score, RSI et signaux précoces. Avec le critère
/// volume désactivé (`volume_actif = false`), la confirmation s'en passe et le score le compte
/// comme acquis ; sans volume (paire calculée) et critère actif, le score plafonne à 70.
pub fn analyser(
    serie: &[Bougie],
    strategie: &ConfigurationStrategie,
    volume_disponible: bool,
) -> Option<AnalyseBougie> {
    let bougie = serie.last()?;
    let tendance = calculer_tendance(serie, bougie, strategie);
    let adx = calculer_adx_detaille(serie, strategie.adx.periode as usize);
    let adx_valide = critere_adx(
        strategie.detection.adx_mode,
        adx.as_ref(),
        strategie.adx.seuil_minimal,
        tendance,
    );

    let periode_volume = strategie.volume.periode_moyenne_mobile as usize;
    let volumes: Vec<f64> = serie.iter().map(|b| b.volume).collect();
    let (cassure_volume, ratio_volume) = valider_cassure_volume(
        bougie.volume,
        &volumes,
        periode_volume,
        strategie.volume.multiplicateur,
    );
    // Sans volume (paire calculée), le critère ne rapporte rien au score : une paire calculée
    // plafonne à 70 et ne déclenche pas d'alerte de score. La confirmation s'en passe.
    let volume_valide = volume_disponible && cassure_volume;
    let volume_exige = volume_disponible && strategie.volume.actif;

    let technique = AnalyseTechnique {
        tendance,
        valeur_adx: adx.map_or(0.0, |m| m.adx),
        adx_valide,
        moyenne_volume: calculer_sma(&volumes, periode_volume).unwrap_or(0.0),
        // Critère désactivé : compté comme acquis, pour que le score suive la confirmation.
        volume_valide: volume_valide || !strategie.volume.actif,
    };
    let (score, est_alerte) = calculer_score(&technique, strategie.score_min_alerte.min(100) as u8);

    let clotures: Vec<f64> = serie.iter().map(|b| b.cloture).collect();
    let rsi = calculer_rsi(&clotures, strategie.detection.periode_rsi as usize);
    let signaux = signaux_precoces(serie, strategie, adx.as_ref());
    let confirmation = DirectionAlerte::depuis_tendance(tendance)
        .filter(|_| adx_valide && (volume_valide || !volume_exige));

    Some(AnalyseBougie {
        tendance,
        adx,
        adx_valide,
        volume_valide,
        ratio_volume: if volume_disponible { ratio_volume } else { 0.0 },
        score,
        est_alerte,
        rsi,
        signaux,
        confirmation,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::indicators::atr::tests::serie;

    fn strategie() -> ConfigurationStrategie {
        crate::config::ConfigurationApplication::depuis_toml(include_str!("../../config.toml"))
            .unwrap()
            .parametrages()
            .generique
    }

    #[test]
    fn critere_adx_selon_le_mode() {
        let m = MesureAdx {
            adx: 20.0,
            di_plus: 10.0,
            di_moins: 30.0,
            croisement: None,
            adx_en_hausse: true,
        };
        assert!(!critere_adx(
            ModeAdx::Seuil,
            Some(&m),
            22.0,
            Tendance::Baissiere
        ));
        assert!(critere_adx(
            ModeAdx::Di,
            Some(&m),
            22.0,
            Tendance::Baissiere
        ));
        assert!(!critere_adx(
            ModeAdx::Di,
            Some(&m),
            22.0,
            Tendance::Haussiere
        ));
        assert!(critere_adx(
            ModeAdx::Pente,
            Some(&m),
            22.0,
            Tendance::Neutre
        ));
        assert!(!critere_adx(ModeAdx::Pente, None, 22.0, Tendance::Neutre));
    }

    #[test]
    fn chute_apres_une_longue_hausse_donne_des_signaux_baissiers() {
        let mut clotures: Vec<f64> = (0..230).map(|i| 100.0 + i as f64).collect();
        clotures.extend((1..=8).map(|i| 329.0 - 4.0 * i as f64));
        // EMA 200 : la tendance de fond reste haussière pendant la chute.
        let mut s = strategie();
        s.filtre_macro.periode_ema = 200;
        let analyse = analyser(&serie(&clotures), &s, true).unwrap();
        let baissiers: Vec<_> = analyse
            .signaux
            .iter()
            .filter(|s| s.direction == DirectionAlerte::Baisse)
            .map(|s| s.signal)
            .collect();
        assert!(
            baissiers.contains(&SignalPrecoce::EcartExtreme),
            "{baissiers:?}"
        );
        assert!(
            baissiers.contains(&SignalPrecoce::CroisementDi),
            "{baissiers:?}"
        );
        // La tendance de fond reste haussière : pas encore de confirmation baissière.
        assert_ne!(analyse.confirmation, Some(DirectionAlerte::Baisse));
        assert!(analyse.rsi.unwrap() < 30.0);
        // Avec l'EMA 50 (réglage par défaut), la même chute est déjà confirmée.
        let rapide = analyser(&serie(&clotures), &strategie(), true).unwrap();
        assert_eq!(rapide.confirmation, Some(DirectionAlerte::Baisse));
    }

    #[test]
    fn volume_desactive_ne_bloque_plus_la_confirmation() {
        let clotures: Vec<f64> = (0..230).map(|i| 100.0 + i as f64).collect();
        let mut s = strategie();
        // Volume constant : jamais de cassure.
        s.volume.actif = true;
        let avec = analyser(&serie(&clotures), &s, true).unwrap();
        assert!(!avec.volume_valide);
        assert_eq!(avec.confirmation, None);
        assert_eq!(avec.score, 70);
        s.volume.actif = false;
        let sans = analyser(&serie(&clotures), &s, true).unwrap();
        assert_eq!(sans.confirmation, Some(DirectionAlerte::Hausse));
        assert_eq!(sans.score, 100);
        assert!(sans.est_alerte);
    }

    #[test]
    fn paire_sans_volume_et_signaux_desactives() {
        let clotures: Vec<f64> = (0..230).map(|i| 100.0 + i as f64).collect();
        let mut s = strategie();
        s.detection.actifs = false;
        s.volume.actif = true;
        let analyse = analyser(&serie(&clotures), &s, false).unwrap();
        assert!(analyse.signaux.is_empty());
        assert!(!analyse.volume_valide);
        assert_eq!(analyse.ratio_volume, 0.0);
        // Hausse régulière : tendance et ADX confirment sans volume, mais le score plafonne à 70.
        assert_eq!(analyse.confirmation, Some(DirectionAlerte::Hausse));
        assert_eq!(analyse.score, 70);
        assert!(!analyse.est_alerte);
        assert!(analyser(&[], &s, true).is_none());
    }
}
