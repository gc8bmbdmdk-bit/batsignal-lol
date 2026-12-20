# Bat Signal LoL : cahier des charges

*Version 1, 20 décembre 2026. Document vivant : on le complète au fil du projet.*

## 1. Le projet en une phrase

Une petite app Windows et Mac pour « appeler » ses potes à une partie de League of Legends : on envoie un signal, et chez eux un portail Hextech s'ouvre à l'écran avec un champion qui les invite à rejoindre la Faille.

## 2. Cadre

- **Usage privé entre amis.** L'app ne sera jamais vendue, publiée sur un store ni diffusée publiquement.
- **Projet de fan non commercial.** Les assets officiels de Riot (Data Dragon, CommunityDragon) peuvent être utilisés dans ce cadre, comme le permet la politique « Legal Jibber Jabber » de Riot.
- **Plateformes :** Windows et macOS, **Windows en priorité**, Mac ensuite.
- **Nombre d'utilisateurs :** 2 ou 3 potes au départ, 5 à 7 au maximum.

## 3. Contraintes techniques fortes

- **Consommation d'énergie quasi nulle.** L'app dort dans la barre des menus (Mac) ou la zone de notification (Windows). Rien ne tourne en dehors de la réception d'un signal : pas d'animation en fond, pas de calcul.
- **Animations précalculées.** Elles sont faites dans Blender et exportées en vidéos à fond transparent (piste : WebM VP9 avec alpha, à valider aussi côté Mac où HEVC avec alpha peut être nécessaire). Elles ne sont lues qu'au moment d'un signal.
- **Lancement automatique au démarrage** du PC, fonctionnement en arrière-plan, **très discrète (presque cachée)**.
- **App légère.** Piste technique : **Tauri**, une seule base de code pour Mac et Windows, app très légère (bien plus qu'Electron). À confirmer.

## 4. Fonctionnalités

### 4.1 Utilisateurs
- Pas de système d'amis : **tous les utilisateurs de l'app sont dans une liste commune.**
- Tout le monde peut envoyer un signal à tout le monde.

### 4.2 Envoi d'un signal
- **Le signal part à tous** les potes d'un coup.
- **Windows :** un raccourci .exe sur le bureau. Un double-clic envoie le signal à tous et affiche localement « Signal envoyé ».
- **Mac :** ouvrir l'app, c'est envoyer le signal.
- **Anti-spam obligatoire :** impossible de renvoyer un signal avant la fin des 5 minutes de suivi.

### 4.2 bis Icône discrète et suivi
- L'icône (zone de notification Windows, barre des menus Mac) montre si l'on peut **renvoyer un signal** ou si l'anti-spam bloque encore.
- **Pendant 5 minutes après l'envoi**, elle affiche le retour de chaque pote : **accepté**, **refusé** ou **pas de réponse** (ce qui veut sans doute dire qu'il est déconnecté).

### 4.3 Réception d'un signal
- **Cas normal :** superposition plein écran avec un léger assombrissement du fond, puis l'animation du portail (voir section 5). Finition « motion design pro ».
- **Si le destinataire est déjà en plein écran** (jeu, film) : pas de superposition, **juste un petit son**.
- Le son est à choisir ensemble.

### 4.4 Réponse
- Bouton **« Signal accepté »** et possibilité de **refuser**.
- L'animation se termine différemment selon la réponse (voir 5.3).
- Quand un pote accepte, les autres reçoivent **une petite notification propre en haut à droite**, au design d'une fenêtre de LoL, avec « X a rejoint l'escouade » ou d'autres messages cools qui varient.
- **Un refus n'est visible que par l'expéditeur**, dans l'icône (hypothèse, à confirmer par Adam).

### 4.5 Réseau, par phases
- **Phase 1 : tests en réseau local uniquement.**
- **Phase 2 :** passage à un serveur gratuit en ligne (pistes : Supabase ou Firebase, à choisir).

## 5. Direction artistique

### 5.1 Ambiance
- Un **portail Hextech en 3D, magique** : lignes dorées art déco, fumée bleue, cœur lumineux. Magique, **pas électrique**.
- Référence : [Hextech Visual Design, Wild Rift (Behance)](https://www.behance.net/gallery/87115887/Hextech-Visual-Design-Wild-Rift).

### 5.2 Storyboard d'Adam (11 keyframes, version 1)
1. Un point lumineux apparaît.
2. Il grandit en portail ovale.
3. Le portail oscille de gauche à droite.
4. Il s'ouvre en profondeur sur la Faille de l'invocateur.
5. Un champion (**Blitzcrank pour la V1**) sort du portail.
6. Il désigne la Faille derrière lui, comme une invitation.

### 5.3 Fins
- **Acceptée :** le champion sourit ou fait un pouce levé, puis tombe dans le portail avec une tête étonnée.
- **Refusée :** le champion est triste et fait un geste d'au revoir.
- Dans les deux cas, **le portail se referme**.

### 5.4 Plus tard
- Variantes de l'animation avec d'autres champions.

## 6. Outils et méthode de production

- **Blender 5.3** piloté par Claude via le serveur MCP Blender (lancé avec `uvx`, Python 3.12).
- Rig de départ : Blitzcrank (fichier « Wild Rift Blitzcrank Rig.blend »), travail dans une scène dédiée « Portail_Hextech » pour ne pas abîmer l'original.
- Export final : vidéo à fond transparent, intégrée dans l'app.

## 7. Ce qui reste à définir

| Sujet | État |
|---|---|
| Son de réception | À choisir ensemble |
| Notification « X a rejoint l'escouade » | Principe validé, design et liste de messages à faire |
| Visibilité des refus | Hypothèse : expéditeur seul, à confirmer |
| Réseau / serveur | Phase 1 : réseau local uniquement. Ensuite : serveur gratuit en ligne, Supabase ou Firebase à choisir |
| Techno de l'app | Piste Tauri (une base Mac + Windows), à confirmer |
| Images de la Faille de l'invocateur pour le fond du portail | À fournir / trouver |
| Format vidéo transparent compatible Windows et Mac | À valider |

## 8. Avancement

Voir `JOURNAL.md` pour l'historique détaillé. En bref : concept validé, Blender MCP installé, premier essai d'animation jugé trop rudimentaire, deuxième essai en cours.
