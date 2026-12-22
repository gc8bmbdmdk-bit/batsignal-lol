# Bat Signal LoL : journal de bord

*Ce qu'on a fait, dans l'ordre. On ajoute une entrée à chaque étape.*

## 20 décembre 2026

### Concept
- Discussion de l'idée : une app « Bat Signal » pour appeler ses potes sur League of Legends, Windows et Mac, usage privé, consommation d'énergie quasi nulle.
- Décisions : liste commune de tous les utilisateurs (pas d'ajout d'amis), tout le monde peut signaler tout le monde, superposition plein écran à la réception sauf si le destinataire est déjà en plein écran (son seul), boutons accepter / refuser, animation « X arrive » chez les autres.

### Direction artistique
- Premières esquisses SVG simples : jugées trop basiques.
- Illustration 2D vectorielle : refusée.
- Choix d'un vrai portail Hextech en 3D (lignes dorées art déco, fumée bleue, cœur lumineux, pas électrique), sur la base de la référence Behance Wild Rift.
- Adam a dessiné un storyboard en 11 keyframes avec Blitzcrank comme champion de la V1, et deux fins (acceptée / refusée).

### Outils
- Installation du serveur MCP Blender pour que Claude pilote Blender.
- Problème : Python 3.15 incompatible. Résolu en lançant le serveur avec `uvx --python 3.12`.
- Dans Blender, il faut cliquer sur « Connect » dans l'onglet BlenderMCP (panneau N) à chaque session.

### Animation
- **Essai 1** (fichier `~/Downloads/Portail_Hextech_essai1.blend`, rendus dans `~/Downloads/Portail_Hextech/`) : jugé rudimentaire. Pas de profondeur, ne suivait pas les keyframes du storyboard. Le fond de la Faille est un placeholder procédural, il faut une vraie image.
- **Essai 2** : en cours.

### Organisation
- Création de ce dossier `~/BatSignalLoL` avec le cahier des charges et ce journal, pour garder une trace écrite du projet hors du dossier Récitations.

### Décisions sur l'app
- 2 ou 3 potes au départ, 5 à 7 au maximum.
- Phase 1 : tests en réseau local uniquement. Serveur gratuit en ligne plus tard (Supabase ou Firebase, à choisir).
- L'app se lance automatiquement au démarrage, tourne en arrière-plan, très discrète et très peu énergivore.

### Décisions sur l'envoi
- Windows d'abord, Mac ensuite.
- Windows : raccourci .exe sur le bureau, double-clic = signal envoyé à tous + message local « Signal envoyé ». Mac : ouvrir l'app = envoyer le signal.
- Anti-spam obligatoire : impossible de renvoyer avant la fin des 5 minutes.
- L'icône discrète indique si on peut renvoyer un signal et, pendant 5 minutes après l'envoi, le retour de chaque pote : accepté, refusé ou pas de réponse (sans doute déconnecté).
- Piste technique : Tauri, une base commune Mac + Windows, app légère.

### Notification d'acceptation
- L'animation « X arrive » est remplacée par une petite notification en haut à droite, au design d'une fenêtre de LoL : « X a rejoint l'escouade » ou d'autres messages cools variés.
- Refus : visible seulement par l'expéditeur dans l'icône (hypothèse, à confirmer par Adam).

### App V1 (réseau local)
- Code dans `app/` (voir `app/README.md`). Techno retenue : **Tauri 2** (Rust + petites pages HTML), une seule base pour Windows et Mac. App Mac : 3,7 Mo.
- Rust installé sur le Mac d'Adam (rustup).
- **Réseau local** : un seul port UDP (47474). Découverte automatique : au démarrage l'app dit « salut » en diffusion, les autres répondent ; la liste des potes est gardée dans `config.json`. Le signal et « X a rejoint » partent à tout le réseau ; « reçu / accepté / refusé » partent à l'expéditeur seul.
- **Envoi** : double-clic sur l'exe / raccourci du bureau (Windows), ouvrir l'app (Mac), ou « Lancer le signal » dans le menu de l'icône. Notif « Signal envoyé ». Anti-spam 5 min (notif « Patience » si on réessaie, icône en anneau vide).
- **Réception** : superposition plein écran, assombrissement, **portail provisoire** animé en canvas (point lumineux → ovale doré, fumée bleue, tourbillon), boutons « Signal accepté » / « Refuser » (Entrée / Échap), fins différentes (éclat + fermeture / fermeture + « À la prochaine »). Emplacement prêt pour la vidéo Blender.
- **Déjà en plein écran** : petit son seulement (provisoire), réponse possible depuis l'icône.
- **Acceptation** : notif en haut à droite style fenêtre LoL, 8 messages qui varient.
- **Icône** : pendant 5 min, statut de chaque pote (✅ accepté, ❌ refusé, 👀 a vu, 💤 pas de réponse). Refus visible seulement par l'expéditeur (confirmé par Adam).
- **Discrétion** : pas d'icône dans le Dock, aucune fenêtre au repos, lancement au démarrage (activé au premier lancement, réglable dans le menu), 0 % de processeur au repos mesuré.
- Premier lancement : petite fenêtre de bienvenue pour choisir son pseudo.
- Tests sur le Mac avec un outil de « faux potes » (`app/tools/faux-pote.mjs`) : accepté, refusé, silencieux et réception du portail fonctionnent.
- **Windows** : le .exe est fabriqué par GitHub Actions dans le dépôt privé `gc8bmbdmdk-bit/batsignal-lol` (onglet Actions → Artifacts). Un .dmg Mac y est aussi fabriqué.

### Fenêtres en style Hextech
- Référence : galerie Behance « Hextech Visual Design // Wild Rift » (bleu nuit, filets dorés art déco, losanges, lueur bleu hextech).
- Refaites : notifications (rejoint / « Signal envoyé » / « Patience »), fenêtre de bienvenue et réglages, et un **panneau de l'icône** qui remplace le menu natif (qu'on ne peut pas habiller).
- Panneau : bouton « Lancer le signal » avec compte à rebours, barre des 5 minutes, statut de chaque pote (a rejoint / a refusé / a vu / pas de réponse), appel entrant avec Accepter / Refuser quand on est en plein écran, pseudo, lancement au démarrage, quitter.
- 2e passe, en suivant la galerie Behance « League of Legends Hextech Visual Identity » : les trois formes du langage Hextech (carré, losange, cercle) en filigrane et en puces, « Hextech Metal » (équerres dorées aux coins, boutons or à extrémités en losange), « Hextech Magic » réservé à l'action principale (bouton bleu énergisé, barre d'énergie du compte à rebours), minuteur façon « Finding Match » sur les notifications, fumée bleue en filaments (`ui/smoke.png`, générée par `tools/make_smoke.py`).
- Polices incluses dans l'app : Cinzel et Mulish (licence libre OFL).
- Non testé sur vrai Windows / Mac pour l'instant : à vérifier avec le .exe et le .dmg construits par GitHub (position du panneau près de l'icône, fermeture au clic ailleurs).

### Portail vidéo dans l'app
- Essais 2 et 3 de l'animation dans Blender. L'essai 3 est retenu : cinq séquences Blitzcrank à fond transparent (intro, boucle d'attente de 32 s, fins « accepte », « refuse » et « timeout »).
- Le portail provisoire en canvas est remplacé par ces vidéos dans `app/ui/overlay.html`, avec les boutons Accepter / Refuser sous Blitzcrank.
- Formats : WebM VP9 avec alpha sur Windows, HEVC avec alpha (.mov) sur Mac. Sur Mac, l'alpha doit être prémultiplié, sinon un liseré blanc crénelé apparaît autour du halo doré.
- Bascule sans saut : la réponse attend le prochain point de repos de la boucle (toutes les 4 s) pour enchaîner la fin.
- Gel de l'intro sur Mac corrigé : les vidéos sont lues en mémoire avant d'être jouées et les suivantes sont décodées un peu plus tard.
- Les vidéos (≈ 100 Mo) restent hors du dépôt : `app/tools/preparer_videos.sh` les copie depuis `~/Downloads/Portail_Hextech` et fabrique les .mov sur Mac.
- Démos filmées sur le Mac d'Adam (`~/BatSignalLoL/demo/final/`).

## 21 décembre 2026

### Fusion
- Les branches `hextech-fenetres` (fenêtres Hextech) et `portail-sequences` (portail vidéo) sont réunies dans la branche principale du dépôt. Les builds Windows et Mac de GitHub passent.

### Décisions
- **Nombre de potes** : pas de limite technique (2 ou 3 au départ).
- **Lancement de LoL à l'acceptation** : accepter un signal ouvrira le client League of Legends.
- **Mises à jour** : manuelles d'abord (on renvoie l'installeur), automatiques ensuite.
- **Serveur en ligne** : prochaine grosse étape, pour jouer sans être sur le même réseau.

### À savoir
- Les installeurs fabriqués par GitHub ne contiennent pas encore les vidéos du portail, puisqu'elles sont hors du dépôt. Seule la version lancée sur le Mac d'Adam après `preparer_videos.sh` les a.

## Prochaines étapes
- Serveur gratuit en ligne (Supabase ou Firebase, à choisir).
- Mettre les vidéos du portail dans les installeurs Windows et Mac.
- Lancer LoL quand on accepte un signal.
- Tester en vrai avec 2 PC (Windows : autoriser l'app dans le pare-feu au premier lancement, réseau « privé ») : panneau de l'icône, portail, notifications.
- Choisir le vrai son de réception.
- Mises à jour automatiques.

## 22 décembre 2026

### Vérification complète de l'app (version 0.2.2)
- **Windows** : les fenêtres ouvertes par un clic (icône, notification, panneau) étaient créées depuis le fil principal, ce qui peut bloquer l'app (limite connue de WebView2). Tout passe maintenant par un autre fil. Une fenêtre agrandie ou notre propre portail ne sont plus pris pour un jeu en plein écran.
- **Mac** : plein écran demandé au système, car la taille de la fenêtre ne suffit pas sur un MacBook à encoche. L'anti-spam et l'expiration des appels tiennent compte de la veille.
- **Portail** : si une vidéo manque ou se fige, l'appel et les boutons s'affichent quand même, et le portail se ferme toujours. Étapes notées dans `journal.txt`. Après une minute sans geste, la boucle se met en pause sur une image de repos.
- **Serveur relais** : délais à la connexion (un réseau coupé au mauvais moment bloquait la réception), un pote qui se reconnecte n'est plus affiché hors ligne, plus de réveils inutiles sans réseau.
- **Appels et anti-spam** : un 2e appel reçu pendant le premier n'est plus perdu, et l'anti-spam local tient après un redémarrage de l'app.
- **Panneau** : les clics sur Accepter / Refuser ne se perdent plus.
