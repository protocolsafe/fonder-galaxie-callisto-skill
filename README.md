# fonder-galaxie-callisto-skill

Une skill [Claude Code](https://claude.com/claude-code) pour tester une offre **avant** de la lancer : un panel d'acheteurs simulés qui dit qui achète, qui refuse, pourquoi, et à quel prix.

Elle marche **seule**, dans n'importe quel projet. Avec [Callisto](https://www.callisto-workflow.fr), elle va plus loin : les acheteurs sont tirés des personas de la **Galaxie du marché**, et les résultats y sont rangés.

Par [Protocol Safe](https://www.protocol-safe.fr), éditeur de Callisto. Licence MIT.

## Ce qu'elle fait

1. Elle rassemble ce qu'on sait des acheteurs : ta description et ce que disent les clients en public (avis, forums) ; avec Callisto, la Galaxie du marché du projet (questionnaire, vraies réponses, personas Beta).
2. Elle en tire une cible, puis distribue de 20 à 100 cartes d'acheteurs (segment, revenu, comportement d'achat, doute), toujours les mêmes pour une même graine.
3. L'agent joue chaque acheteur, par lots de 10, **sans sous-agent** : un panel complet coûte une fraction d'un essaim d'agents.
4. L'outil `panel` (Rust) vérifie chaque réponse et fait le décompte : taux d'achat par persona, par comportement et par doute, prix acceptables (Van Westendorp), les « non » dans les mots des acheteurs, ce qui les ferait changer d'avis.
5. Le bilan donne les questions à poser à de **vrais clients**, qui confirment ou contredisent le panel. Avec Callisto, tout est rangé dans la Galaxie : personas manquants proposés, analyse demandée, questions pour les vraies personnes (personas Alpha).

Un panel simulé ne remplace jamais de vrais clients : il dit quoi leur demander. Le bilan est toujours marqué « simulation ».

## Installer

```bash
git clone https://github.com/protocolsafe/fonder-galaxie-callisto-skill ~/.claude/skills/fonder-galaxie-callisto-skill
```

Il faut Rust et `cargo` (https://rustup.rs) : l'outil `panel` se compile au premier appel, une seule dépendance (`serde_json`). Pour la Galaxie du marché, branche ton agent sur Callisto avec la permission « galaxie » : la skill s'en sert dès qu'elle la trouve.

## L'outil seul

```bash
cargo run -q --release -- distribue --cible exemple-cible.json --dossier panel --n 20
cargo run -q --release -- ajoute --dossier panel < reponses.jsonl
cargo run -q --release -- verifie --dossier panel
cargo run -q --release -- bilan --dossier panel --sortie bilan.md
```
