; Ajouts à l'installateur Windows (NSIS) de Bat Signal LoL.
;
; Raccourci « Bat Signal LoL - Panneau » dans le menu Démarrer : ouvre le panneau
; (escouade, réglages, statuts) sans lancer de signal. Secours utile quand
; l'icône est cachée dans la flèche ^ de la barre des tâches (cas par défaut
; sous Windows 11).

!macro NSIS_HOOK_POSTINSTALL
  CreateShortCut "$SMPROGRAMS\${PRODUCTNAME} - Panneau.lnk" "$INSTDIR\${MAINBINARYNAME}.exe" "--panneau" "$INSTDIR\${MAINBINARYNAME}.exe" 0
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  Delete "$SMPROGRAMS\${PRODUCTNAME} - Panneau.lnk"
!macroend
