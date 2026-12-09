# Attributs SMART et logique d'analyse

DiskScope ne réinvente pas les valeurs SMART : il lit ce que le disque et
`smartctl`/`nvme-cli` rapportent, puis ajoute une interprétation honnête.

## Principes

1. **Absent ≠ zéro.** Chaque champ est optionnel. Un attribut que le disque
   n'expose pas est affiché `n/a`, jamais `0`.
2. **Valeur normalisée ≠ valeur brute.** Les attributs SATA ont une valeur
   normalisée (100 = meilleur, elle diminue quand le disque se dégrade), un
   pire historique, un seuil constructeur, et une valeur brute cumulative.
   DiskScope affiche les deux et interprète principalement la valeur brute.
3. **Les ID ne sont pas universels.** Un même ID peut avoir un sens différent
   selon le fabricant. Le nom fourni par `smartctl` est toujours conservé.
4. **Un attribut isolé n'est pas un verdict.** Un secteur réalloué est un
   avertissement ; un disque est déclaré critique seulement sur un faisceau
   d'indices ou sur le verdict du disque lui-même.

## Attributs SATA interprétés

| ID | Nom usuel | Sens | Interprétation DiskScope |
| --- | --- | --- | --- |
| 1 | Raw Read Error Rate | Taux d'erreurs de lecture (encodage fabricant) | Informatif ; ne pas comparer entre fabricants |
| 3 | Spin-Up Time | Temps de montée en rotation | Informatif (HDD) |
| 4 | Start/Stop Count | Cycles de démarrage/arrêt | Informatif |
| 5 | Reallocated Sector Count | Secteurs défectueux remappés | Avertissement si > 0 ; critique si corrélé à 197/198 |
| 7 | Seek Error Rate | Erreurs de positionnement | Informatif (encodage fabricant) |
| 9 | Power-On Hours | Heures d'allumage | Affiché + durée lisible |
| 10 | Spin Retry Count | Échecs de démarrage moteur | Avertissement possible si en échec |
| 12 | Power Cycle Count | Nombre de cycles d'alimentation | Affiché |
| 173/177 | Wear Leveling Count | Usure SSD (selon fabricant) | Sert au calcul de la vie restante |
| 190/194 | Temperature | Température (°C) | Seuils configurable (50/60 °C par défaut) |
| 192 | Power-Off Retract / Unsafe Shutdown | Arrêts non sûrs | Informatif |
| 193 | Load Cycle Count | Cycles de tête (HDD) | Informatif |
| 196 | Reallocated Event Count | Événements de réallocation | Contexte média |
| 197 | Current Pending Sector Count | Secteurs instables en attente | Avertissement si > 0 |
| 198 | Offline Uncorrectable | Secteurs illisibles hors ligne | Avertissement si > 0 |
| 199 | UDMA CRC Error Count | Erreurs de transmission SATA | Avertissement orienté câble/connecteur |
| 231 | SSD Life Left | Vie restante SSD | Affiché, usure |
| 233 | Media Wearout Indicator | Usure média (Intel…) | Affiché, usure |
| 241/242 | Total LBAs Written/Read | Volume écrit/lu | Informatif |

Un attribut marqué `prefailure` par le constructeur et dont la valeur
normalisée atteint le seuil, ou tout attribut avec `when_failed` renseigné,
est signalé sérieusement par DiskScope (le disque lui-même le juge douteux).

## Champs NVMe

| Champ | Signification | Utilisation |
| --- | --- | --- |
| `critical_warning` | Bitfield : spare bas, température, fiabilité, read-only, sauvegarde mémoire volatile, PMR read-only | Critique si ≠ 0, décodé en texte |
| Composite temperature | Température composite | Seuils de température |
| Available spare | Spare restant (%) | Critique si sous le seuil du disque |
| Available spare threshold | Seuil constructeur | Comparaison |
| Percentage used | Estimation d'endurance consommée | Seuils d'usure |
| Data units read/written | Volume cumulé (1 unité = 1000 × 512 octets) | Affiché en octets |
| Host read/write commands | Commandes hôte | Informatif |
| Controller busy time | Minutes d'occupation | Informatif |
| Power cycles / Power-on hours | Cycles / heures | Affiché |
| Unsafe shutdowns | Arrêts brutaux | Informatif |
| Media and data integrity errors | Erreurs média | Avertissement si > 0 |
| Error information log entries | Entrées du journal d'erreurs | Informatif |
| Warning temperature time | Minutes au-dessus du seuil d'alerte | Informatif |
| Critical composite temperature time | Minutes en température critique | Informatif |

La température NVMe brute peut être en kelvin selon l'outil. DiskScope
normalise toute valeur > 200 en Celsius (un disque ne peut pas être à 300 °C).

## Règles d'état

Les seuils par défaut sont dans la configuration :

| Règle | Défaut | Effet |
| --- | --- | --- |
| Température avertissement | 50 °C | Avertissement |
| Température critique | 60 °C | Critique |
| Secteurs réalloués | ≥ 1 | Avertissement |
| Secteurs en attente | ≥ 1 | Avertissement |
| Erreurs média NVMe | ≥ 1 | Avertissement |
| Usure SSD avertissement | 80 % | Avertissement |
| Usure SSD critique | 95 % | Critique |

Escalade vers **critique** :

- `smart_status.passed = false` (verdict du disque) ;
- `critical_warning` NVMe ≠ 0 ;
- spare NVMe sous le seuil constructeur ;
- au moins deux indicateurs média SATA simultanément non nuls
  (réalloués + en attente + non corrigeables) ;
- attribut SATA marqué en échec par le disque ;
- défauts SCSI cumulés avec erreurs non corrigées.

Ne sont **pas** des pannes à eux seuls : température élevée (problème de
refroidissement), CRC (câble), arrêts brutaux, entrées de journal d'erreurs
anciennes. DiskScope le dit explicitement dans les messages.

## Statuts affichés

| Statut | Marqueur | Couleur | Sens |
| --- | --- | --- | --- |
| OK | `● OK` | Vert | Aucun problème détecté |
| Warning | `▲ WARN` | Jaune | Problème à surveiller |
| Critical | `✖ CRIT` | Rouge | Action requise, sauvegarde conseillée |
| Unknown | `? N/A` | Gris | Données indisponibles (permissions, outil, matériel) |
