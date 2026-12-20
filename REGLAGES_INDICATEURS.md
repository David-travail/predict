# Predict – Réglages des indicateurs et niveaux d'alerte

Unité de temps : **1d** pour toutes les paires (inchangée). Le 4h est prévu en phase 2.
Ces valeurs sont des points de départ, à ajuster d'après le rapport de backtest.
Mise à jour du 20/12/2026 : les réglages de **confirmation** ont été revus d'après le backtest sur l'historique réel 2020-2026 (voir `claude/ANALYSE_COHERENCE_ALERTES.md`). Les anciennes valeurs restent indiquées pour comparaison.

## Indicateurs de détection (nouveaux, précoces)

| Indicateur | Réglage | Signal |
|---|---|---|
| RSI | 14 bougies | Sert à la divergence |
| Pivots (creux et sommets) | 5 bougies de chaque côté (validés après 5 jours) | Sert à la structure et à la divergence |
| Cassure de structure | Dernier creux pivot | Clôture sous le dernier creux, après un sommet plus bas que le précédent |
| Écart en ATR | Plus haut des 22 dernières bougies − 3 × ATR (ATR 10) | Clôture sous ce niveau |
| Divergence RSI | Valable 10 bougies après le sommet | Sommet de prix plus haut, sommet de RSI plus bas |
| DI+/DI− | 14 bougies | DI− passe au-dessus de DI+ |

## Indicateurs de confirmation (réglages révisés le 20/12/2026)

| Indicateur | Ancien réglage | **Nouveau réglage** | Raison (backtest) |
|---|---|---|---|
| EMA | 200 | **50** (plateau efficace : 40 à 60) | La 200 est trop lente : confirmation à −35 % du sommet et +56 % du creux en médiane |
| Supertrend | ATR 10, ×3,5 | **ATR 10, ×3,0** | Sans effet notable entre ×2 et ×3,5 ; ×3,0 retenu |
| ADX | 14, seuil 28 (mode `seuil`) | **14, seuil 22** (plateau : 18 à 25), mode `seuil` | Le seuil 28 retarde les confirmations |
| Volume | > 1,5 × SMA 20 | **Désactivé** (alternative : > 1,2 × SMA 20) | Le filtre ×1,5 est le plus pénalisant (quantité 1,22 contre 1,50 sans) |

Résultat sur BTC, ETH, SOL, XRP en euros (sortie à la confirmation baissière, retour à la confirmation haussière, frais 0,25 % par ordre) :

| | Ancien | Nouveau |
|---|---|---|
| Quantité finale de crypto (moyenne géométrique, 1,00 = tout garder) | 1,19 | **3,14** |
| BTC / ETH / SOL / XRP | 0,85 / 1,61 / 7,22 / 0,20 | 1,39 / 3,75 / 7,48 / 2,50 |
| Creux moyen | −71 % | −58 % |
| Transactions sur 6 ans (4 paires) | 50 | 142 |

Réserves : test sur le même échantillon (deux grands cycles), pas de test hors période ; trois fois plus d'ordres. Faire tourner les deux jeux de réglages en parallèle quelques semaines avant de basculer. Les paires de rotation et PAXG n'ont pas été testées avec cette méthode.

## Paires

| Famille | Paires | Rôle |
|---|---|---|
| Exposition | BTCEUR, ETHEUR, SOLEUR, XRPEUR | Le marché baisse-t-il ? |
| Rotation (calculées) | ETHBTC, SOLBTC, XRPBTC | L'altcoin fait-il mieux ou moins bien que le BTC ? |
| Refuge | PAXGEUR, PAXGBTC (calculée) | L'or fait-il mieux que le BTC ? |

## Niveaux d'alerte

| Niveau | Condition | Notification |
|---|---|---|
| 🟢 Calme | 0 signal de détection | **Jamais** (517 lignes sur 1 139 dans le journal : bruit) |
| 👀 Observation | 1 signal de détection | IHM seulement |
| ⚠️ Vigilance | Au moins 2 signaux de détection concordants sur une paire | **IHM seulement par défaut** (Telegram en option, désactivé) |
| 🟠 Vigilance générale | 3 paires d'exposition sur 4 en Vigilance, ou toutes les paires de rotation en Vigilance baissière | **IHM seulement par défaut** (Telegram en option, désactivé) |
| 🔴 Retournement confirmé | EMA 50 + Supertrend dans le nouveau sens, + ADX ≥ 22 (volume désactivé) | Telegram : **signal d'action** |
| 🔵 Reprise confirmée | Même logique dans le sens de la hausse | Telegram : **signal d'action** |

Pourquoi les niveaux précoces ne notifient plus : à 30 jours, la baisse suit dans 55 % des cas après ⚠️ et 63 % après 🟠, pour environ 50 % au hasard. Sortir dessus fait tomber la quantité de crypto conservée de 1,2 à 0,35-0,57. À l'inverse, 72 % de baisse suit un 🔴 et 72 % de hausse un 🔵 (à 30 jours). Les niveaux précoces servent d'information, pas de déclencheur.

Pour chaque paire, une seule notification est envoyée par niveau et par direction, jusqu'à ce que le niveau change.

Les horodatages du journal sont l'heure d'**ouverture** de la bougie ; le prix affiché est sa clôture. L'alerte est donc émise 24 h après la date affichée.

## Extrait `parametres.toml` correspondant

```toml
[defaut]
timeframe = "1d"
# Confirmation (révisé le 20/12/2026 ; anciennes valeurs entre parenthèses)
ema_period = 50              # (200)
use_supertrend = true
supertrend_period = 10
supertrend_multiplier = 3.0  # (3.5)
adx_period = 14
adx_min_threshold = 22       # (28)
adx_mode = "seuil"          # seuil | di | pente
volume_actif = false         # nouvelle clé, défaut true ; (filtre actif)
volume_sma_period = 20
volume_multiplier = 1.5      # ignoré si volume_actif = false ; alternative : 1.2
# Détection (nouveau)
signaux_precoces_actifs = true
rsi_period = 14
pivot_fenetre = 5
ecart_periode = 22
ecart_atr_mult = 3.0
divergence_validite = 10
min_signaux_precoces = 2
sources_min = 2
```

Dans `config.toml` : `min_paires_diffusion = 3`.

Notifications Telegram (`[telegram.notifications]`) : `trend_reversal` et `trend_recovery` à `true` ; `trend_warning` et `trend_warning_global` à `false` par défaut.
