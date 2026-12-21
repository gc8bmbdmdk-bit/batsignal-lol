# Bat Signal LoL : cahier des charges

*Version 2, 21 décembre 2026 (version 1 : 20 décembre). Document vivant : on le complète au fil du projet.*

## 1. Le projet en une phrase

Une petite app Windows et Mac pour « appeler » ses potes à une partie de League of Legends : on envoie un signal, et chez eux un portail Hextech s'ouvre à l'écran avec un champion qui les invite à rejoindre la Faille.

## 2. Cadre

- **Usage privé entre amis.** L'app ne sera jamais vendue, publiée sur un store ni diffusée publiquement.
- **Projet de fan non commercial.** Les assets officiels de Riot (Data Dragon, CommunityDragon) peuvent être utilisés dans ce cadre, comme le permet la politique « Legal Jibber Jabber » de Riot.
- **Plateformes :** Windows et macOS, **Windows en priorité**, Mac ensuite.
- **Nombre d'utilisateurs :** 2 ou 3 potes au départ. **Aucune limite technique** : l'app fonctionne avec autant de potes qu'on veut (au début on pensait plafonner à 5 à 7).

## 3. Contraintes techniques fortes

- **Consommation d'énergie quasi nulle.** L'app dort dans la barre des menus (Mac) ou la zone de notification (Windows). Rien ne tourne en dehors de la réception d'un signal : pas d'animation en fond, pas de calcul.
- **Animations précalculées.** Elles sont faites dans Blender et exportées en vidéos à fond transparent, lues seulement au moment d'un signal. Formats validés : **WebM VP9 avec alpha sur Windows**, **HEVC avec alpha (.mov) sur Mac** (alpha prémultiplié, sinon liseré blanc autour du halo doré). L'app choisit le bon format toute seule.
- **Lancement automatique au démarrage** du PC, fonctionnement en arrière-plan, **très discrète (presque cachée)**.
- **App légère.** **Tauri 2**, une seule base de code pour Mac et Windows (app Mac de 3,7 Mo).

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
- Boutons **« Accepter »** et **« Refuser »** sous Blitzcrank (raccourcis Entrée / Échap). Sans réponse au bout de 5 minutes, fin « timeout ».
- **Lancement de LoL à l'acceptation (à faire) :** quand on accepte, l'app ouvre le client League of Legends pour gagner du temps.
- L'animation se termine différemment selon la réponse (voir 5.3).
- Quand un pote accepte, les autres reçoivent **une petite notification propre en haut à droite**, au design d'une fenêtre de LoL, avec « X a rejoint l'escouade » ou d'autres messages cools qui varient.
- **Un refus n'est visible que par l'expéditeur**, dans l'icône (confirmé).

### 4.5 Réseau, par phases
- **Phase 1 (faite) : réseau local.** Un seul port UDP (47474), découverte automatique des potes sur le même réseau.
- **Phase 2 (prochaine étape) :** serveur gratuit en ligne pour jouer chacun chez soi (pistes : Supabase ou Firebase, à choisir). Il remplace le réseau local pour la découverte des potes et l'envoi des signaux et des réponses, sans changer le reste de l'app.

### 4.6 Fenêtres de l'app (style Hextech)
- Toutes les fenêtres suivent le style Hextech de LoL (bleu nuit, filets dorés art déco, losanges, lueur bleue, polices Cinzel et Mulish) : notifications en haut à droite, fenêtre de bienvenue / pseudo, et **panneau de l'icône** qui remplace le menu natif.
- Panneau de l'icône : « Lancer le signal » avec compte à rebours des 5 minutes, statut de chaque pote (a rejoint, a refusé, a vu, pas de réponse), réponse à un appel quand on est en plein écran, pseudo, lancement au démarrage, quitter.

### 4.7 Installation et mises à jour
- Installeurs fabriqués automatiquement par GitHub : **.exe** pour Windows (installeur + version portable), **.dmg** pour Mac.
- **Mises à jour manuelles d'abord** : on envoie le nouvel installeur aux potes, qui le relancent.
- **Mises à jour automatiques ensuite** : l'app vérifie toute seule s'il existe une nouvelle version et l'installe.
- Les vidéos du portail (≈ 100 Mo) ne sont pas dans le dépôt de code : elles sont préparées à part (`app/tools/preparer_videos.sh`) et doivent être ajoutées aux installeurs.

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

### 5.4 Version produite (essai 3, intégrée dans l'app)
Cinq séquences vidéo Blitzcrank, à fond transparent :
1. **Intro** (une fois) : le portail apparaît, oscille, s'ouvre sur la Faille, Blitzcrank sort et invite.
2. **Boucle d'attente** de 32 s, rejouée tant qu'il n'y a pas de réponse.
3. **Fin « accepte »**, 4. **fin « refuse »**, 5. **fin « timeout »** (5 minutes sans réponse).

La réponse attend le prochain point de repos de la boucle (toutes les 4 s) pour enchaîner la fin sans saut d'image.

### 5.5 Plus tard
- Variantes de l'animation avec d'autres champions.

## 6. Outils et méthode de production

- **Blender 5.3** piloté par Claude via le serveur MCP Blender (lancé avec `uvx`, Python 3.12).
- Rig de départ : Blitzcrank (fichier « Wild Rift Blitzcrank Rig.blend »), travail dans une scène dédiée « Portail_Hextech » pour ne pas abîmer l'original.
- Export final : vidéo à fond transparent, intégrée dans l'app.

## 7. Ce qui reste à faire ou à définir

| Sujet | État |
|---|---|
| Serveur en ligne (phase 2) | Prochaine étape. Supabase ou Firebase, à choisir |
| Lancement de LoL à l'acceptation | Décidé, à développer |
| Vidéos du portail dans les installeurs | À faire : elles sont hors du dépôt de code, les installeurs GitHub ne les contiennent pas encore |
| Mises à jour | Manuelles d'abord, automatiques ensuite (à développer) |
| Test en vrai sur Windows et Mac | À faire (2 PC, même réseau) : panneau de l'icône, pare-feu Windows |
| Son de réception | À choisir ensemble (provisoire pour l'instant) |
| Notification « X a rejoint l'escouade » | Faite (style Hextech, 8 messages) |
| Visibilité des refus | Confirmé : expéditeur seul |
| Techno de l'app | Tauri 2 (faite, dans `app/`) |
| Format vidéo transparent | Validé : WebM VP9 alpha (Windows), HEVC alpha (Mac) |
| Fenêtres de l'app | Faites, style Hextech |
| Nombre de potes | Pas de limite technique |

## 8. Avancement

Voir `JOURNAL.md` pour l'historique détaillé. En bref : app V1 en réseau local faite (Tauri 2), fenêtres en style Hextech, portail vidéo Blitzcrank en 5 séquences branché dans l'app et testé sur Mac. Tout est réuni dans la branche principale du dépôt. Prochaines étapes : serveur en ligne, vidéos dans les installeurs, lancement de LoL, test en vrai avec les potes.
