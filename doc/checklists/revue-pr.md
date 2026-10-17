# Revue d'une PR

La porte (`cargo xtask ci`) fait la revue mécanique ; la revue humaine porte sur le sens.

**Salle blanche et actifs**
- [ ] Aucun actif ni texte issu d'un produit propriétaire ; nouveaux actifs attribués
- [ ] Aucun code copié d'un projet sous licence incompatible ; nouvelles dépendances permissives et justifiées

**Architecture**
- [ ] Le comportement est dans une commande (pas dans l'interface)
- [ ] Les couches sont respectées (l'outil le dit) et le partage des responsabilités a du sens
- [ ] Aucun accès disque hors `engine::io`

**Robustesse**
- [ ] Aucune nouvelle entrée externe sans validation ni plafond
- [ ] Un plantage corrigé a son test de régression

**Preuves et honnêteté**
- [ ] Le comportement observé est écrit et testé ; les différences volontaires sont justifiées
- [ ] Les chiffres changés dans les docs sont mesurés (outil) ou disent leur méthode
- [ ] Le journal dit les limites (« still missing: … »)
- [ ] Les captures (interface) sont de notre logiciel uniquement

**Décisions**
- [ ] Rien d'irréversible ou relevant du propriétaire n'a été décidé sans lui
