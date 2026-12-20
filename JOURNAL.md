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

## Prochaines étapes
- Terminer l'essai 2 de l'animation.
- Discuter de l'app elle-même : valider Tauri, son, design de la notification et liste des messages, visibilité des refus, découverte des potes sur le réseau local.
