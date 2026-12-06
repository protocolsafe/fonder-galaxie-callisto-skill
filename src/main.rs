//! Panel d'acheteurs simulés (skill fonder-galaxie-callisto-skill), avec ou sans Callisto.
//!
//! La même cible, le même n et la même graine donnent toujours les mêmes cartes.

use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const AIDE: &str = "Panel d'acheteurs simulés (skill fonder-galaxie-callisto-skill), avec ou sans Callisto.

  panel distribue --cible cible.json --dossier D [--n 20] [--graine 7]   cartes d'acheteurs et lots de 10
  panel ajoute --dossier D < reponses.jsonl                            range les réponses valides (une par ligne)
  panel verifie --dossier D                                            cartes sans réponse valide
  panel bilan --dossier D [--sortie fichier.md]                        décompte en Markdown

La même cible, le même n et la même graine donnent toujours les mêmes cartes.
Code de sortie : 0 conforme, 1 réponse refusée ou manquante, 2 usage ou fichier invalide.";

const LOT: usize = 10;
const N_MAX: usize = 100;
const DECISIONS: [&str; 3] = ["achete", "peut-etre", "non"];
const PRIX: [&str; 4] = ["trop_bon_marche", "bonne_affaire", "cher", "trop_cher"];

struct Refus(String);
type R<T> = Result<T, Refus>;

fn refus<T>(m: impl Into<String>) -> R<T> {
    Err(Refus(m.into()))
}

/// Générateur déterministe (SplitMix64) : mêmes cartes pour une même graine, sur toute machine.
struct Hasard(u64);

impl Hasard {
    fn suivant(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn flottant(&mut self) -> f64 {
        (self.suivant() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn indice(&mut self, n: usize) -> usize {
        (self.suivant() % n as u64) as usize
    }
    fn melange<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = self.indice(i + 1);
            v.swap(i, j);
        }
    }
}

/// Valeur « vide » au sens de la cible : absente, nulle, texte ou liste vide, zéro, faux.
fn vide(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => true,
        Some(Value::Bool(b)) => !b,
        Some(Value::Number(n)) => n.as_f64() == Some(0.0),
        Some(Value::String(s)) => s.is_empty(),
        Some(Value::Array(a)) => a.is_empty(),
        Some(Value::Object(o)) => o.is_empty(),
    }
}

fn texte<'a>(v: &'a Value, cle: &str) -> &'a str {
    v.get(cle).and_then(Value::as_str).unwrap_or("")
}

fn liste<'a>(v: &'a Value, cle: &str) -> &'a [Value] {
    v.get(cle).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

/// Répartit n selon les parts, exactement (plus forts restes).
fn quotas(elements: &[Value], n: usize) -> R<Vec<usize>> {
    let parts: Vec<f64> = elements.iter().map(|e| e.get("part").and_then(Value::as_f64).unwrap_or(0.0)).collect();
    let total: f64 = parts.iter().sum();
    if total <= 0.0 || parts.iter().any(|p| *p < 0.0) {
        return refus("les parts doivent être positives");
    }
    let bruts: Vec<f64> = parts.iter().map(|p| p * n as f64 / total).collect();
    let mut entiers: Vec<usize> = bruts.iter().map(|b| b.floor() as usize).collect();
    let reste = n.saturating_sub(entiers.iter().sum());
    let mut ordre: Vec<usize> = (0..bruts.len()).collect();
    ordre.sort_by(|&a, &b| {
        let (ra, rb) = (bruts[a] - entiers[a] as f64, bruts[b] - entiers[b] as f64);
        rb.partial_cmp(&ra).unwrap_or(std::cmp::Ordering::Equal)
    });
    for &i in ordre.iter().take(reste) {
        entiers[i] += 1;
    }
    Ok(entiers)
}

fn valide_cible(c: &Value) -> R<()> {
    if !c.is_object() {
        return refus("cible : un objet JSON est attendu");
    }
    for cle in ["projet", "offre", "segments", "comportements", "objections"] {
        if vide(c.get(cle)) {
            return refus(format!("cible : « {cle} » manque"));
        }
    }
    if texte(c, "projet").is_empty() || texte(c, "offre").is_empty() {
        return refus("cible : « projet » et « offre » sont des textes");
    }
    for cle in ["segments", "comportements", "objections"] {
        if !c[cle].is_array() {
            return refus(format!("cible : « {cle} » est une liste"));
        }
    }
    for s in liste(c, "segments") {
        if texte(s, "nom").is_empty() || s.get("part").and_then(Value::as_f64).is_none() {
            return refus("cible : chaque segment a un nom et une part");
        }
        if let Some(r) = s.get("revenu").filter(|r| !r.is_null()) {
            let bornes: Vec<f64> = r.as_array().map(|a| a.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
            if r.as_array().map(Vec::len) != Some(2) || bornes.len() != 2 || !(0.0 <= bornes[0] && bornes[0] <= bornes[1]) {
                return refus(format!("cible : revenu de « {} » = [bas, haut]", texte(s, "nom")));
            }
        }
    }
    for b in liste(c, "comportements") {
        if texte(b, "nom").is_empty() || b.get("part").and_then(Value::as_f64).is_none() {
            return refus("cible : chaque comportement a un nom et une part");
        }
    }
    if liste(c, "objections").iter().any(|o| o.as_str().is_none_or(str::is_empty)) {
        return refus("cible : « objections » = liste de textes");
    }
    if liste(c, "habitudes").iter().any(|o| o.as_str().is_none()) {
        return refus("cible : « habitudes » = liste de textes");
    }
    Ok(())
}

fn distribue(cible: &Value, n: usize, graine: u64) -> R<Vec<Value>> {
    valide_cible(cible)?;
    if !(1..=N_MAX).contains(&n) {
        return refus(format!("n entre 1 et {N_MAX}"));
    }
    let mut hasard = Hasard(graine);
    let etale = |elements: &[Value]| -> R<Vec<Value>> {
        Ok(elements.iter().zip(quotas(elements, n)?).flat_map(|(e, q)| std::iter::repeat_n(e.clone(), q)).collect())
    };
    let segments = etale(liste(cible, "segments"))?;
    let mut comportements = etale(liste(cible, "comportements"))?;
    let obj = liste(cible, "objections");
    let mut objections: Vec<&str> = (0..n).map(|i| obj[i % obj.len()].as_str().unwrap_or("")).collect();
    hasard.melange(&mut comportements);
    hasard.melange(&mut objections);
    let habitudes = liste(cible, "habitudes");
    let mut cartes = Vec::with_capacity(n);
    for (i, ((s, b), o)) in segments.iter().zip(&comportements).zip(&objections).enumerate() {
        let persona = s.get("persona").or_else(|| s.get("persona_beta")).and_then(Value::as_str).unwrap_or("");
        let mut carte = Map::new();
        carte.insert("id".into(), json!(format!("A{:03}", i + 1)));
        carte.insert("segment".into(), json!(texte(s, "nom")));
        carte.insert("persona_beta".into(), json!(persona));
        carte.insert("comportement".into(), json!(texte(b, "nom")));
        carte.insert("comment".into(), json!(texte(b, "comment")));
        carte.insert("objection".into(), json!(o));
        if let Some(r) = s.get("revenu").and_then(Value::as_array) {
            let (bas, haut) = (r[0].as_f64().unwrap_or(0.0), r[1].as_f64().unwrap_or(0.0));
            let tire = bas + (haut - bas) * hasard.flottant();
            carte.insert("revenu".into(), json!((tire / 100.0).round() * 100.0));
        }
        if !habitudes.is_empty() {
            carte.insert("habitude".into(), habitudes[hasard.indice(habitudes.len())].clone());
        }
        cartes.push(Value::Object(carte));
    }
    Ok(cartes)
}

fn brief(cible: &Value, lot: &[Value], numero: usize, total: usize) -> String {
    let mut l = vec![
        format!("# Lot {numero}/{total} : {}", texte(cible, "projet")),
        String::new(),
        "Ce que chaque acheteur voit, et rien d'autre :".into(),
        String::new(),
        format!("> {}", texte(cible, "offre").trim().replace('\n', "\n> ")),
        String::new(),
        "Pour chaque carte, dans un ordre mélangé : deviens cette personne, avec son revenu, son habitude et son \
         objection. Décide comme elle, avec ses mots. Ne regarde ni les autres cartes ni les lots précédents. Un « non » \
         honnête vaut mieux qu'un « oui » poli."
            .into(),
        String::new(),
        "Une ligne JSON par carte, à passer à `panel ajoute` :".into(),
        "`{\"id\": \"A001\", \"decision\": \"achete|peut-etre|non\", \"raison\": \"…\", \"bascule\": \"ce qui la ferait changer d'avis\", \
         \"prix\": {\"trop_bon_marche\": 0, \"bonne_affaire\": 0, \"cher\": 0, \"trop_cher\": 0}}`"
            .into(),
        String::new(),
    ];
    for c in lot {
        let persona = texte(c, "persona_beta");
        l.push(format!("## {} : {}{}", texte(c, "id"), texte(c, "segment"),
            if persona.is_empty() { String::new() } else { format!(" (persona « {persona} »)") }));
        let comment = texte(c, "comment");
        l.push(format!("- Comportement : {}{}", texte(c, "comportement"),
            if comment.is_empty() { String::new() } else { format!(" ({comment})") }));
        if let Some(r) = c.get("revenu").and_then(Value::as_f64) {
            l.push(format!("- Revenu : {r:.0} € par mois"));
        }
        if let Some(h) = c.get("habitude").and_then(Value::as_str) {
            l.push(format!("- Habitude : {h}"));
        }
        l.push(format!("- Son doute : {}", texte(c, "objection")));
        l.push(String::new());
    }
    l.join("\n")
}

fn lire_json(chemin: &Path) -> R<Value> {
    let brut = fs::read_to_string(chemin).map_err(|e| Refus(format!("{} illisible : {e}", chemin.display())))?;
    serde_json::from_str(&brut).map_err(|e| Refus(format!("{} illisible : {e}", chemin.display())))
}

fn ecrire(chemin: &Path, contenu: &str) -> R<()> {
    fs::write(chemin, contenu).map_err(|e| Refus(format!("{} : écriture impossible ({e})", chemin.display())))
}

fn etat(dossier: &Path) -> R<(Vec<Value>, HashMap<String, Value>)> {
    let cartes = match lire_json(&dossier.join("cartes.json"))? {
        Value::Array(a) => a,
        _ => return refus("cartes.json : liste attendue"),
    };
    let mut reponses = HashMap::new();
    let f = dossier.join("reponses.jsonl");
    if f.exists() {
        let brut = fs::read_to_string(&f).map_err(|e| Refus(format!("{} illisible : {e}", f.display())))?;
        for (n, ligne) in brut.lines().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
            let r: Value = serde_json::from_str(ligne).map_err(|_| Refus(format!("reponses.jsonl ligne {} : JSON invalide", n + 1)))?;
            reponses.insert(texte(&r, "id").to_string(), r);
        }
    }
    Ok((cartes, reponses))
}

fn probleme(r: &Value, ids: &HashSet<String>) -> Option<String> {
    if !r.is_object() {
        return Some("pas un objet JSON".into());
    }
    match r.get("id").and_then(Value::as_str) {
        Some(id) if ids.contains(id) => {}
        _ => return Some(format!("id inconnu : {}", r.get("id").map_or("absent".into(), Value::to_string))),
    }
    if !DECISIONS.contains(&texte(r, "decision")) {
        return Some("decision : achete, peut-etre ou non".into());
    }
    for cle in ["raison", "bascule"] {
        if texte(r, cle).trim().is_empty() {
            return Some(format!("{cle} manque"));
        }
    }
    let seuils: Vec<f64> = PRIX.iter().filter_map(|k| r.get("prix")?.get(*k)?.as_f64()).filter(|x| *x >= 0.0).collect();
    if seuils.len() != PRIX.len() {
        return Some("prix : les quatre seuils, en nombres positifs".into());
    }
    if seuils.windows(2).any(|w| w[0] > w[1]) {
        return Some("prix : trop_bon_marche ≤ bonne_affaire ≤ cher ≤ trop_cher".into());
    }
    None
}

fn ajoute(dossier: &Path, entree: &str) -> R<(usize, Vec<String>)> {
    let (cartes, mut reponses) = etat(dossier)?;
    let ids: HashSet<String> = cartes.iter().map(|c| texte(c, "id").to_string()).collect();
    let (mut acceptees, mut refus) = (0, Vec::new());
    for (n, ligne) in entree.lines().enumerate() {
        if ligne.trim().is_empty() {
            continue;
        }
        let r: Value = match serde_json::from_str(ligne) {
            Ok(r) => r,
            Err(_) => {
                refus.push(format!("ligne {} : JSON invalide", n + 1));
                continue;
            }
        };
        if let Some(p) = probleme(&r, &ids) {
            refus.push(format!("ligne {} : {p}", n + 1));
            continue;
        }
        let garde: Map<String, Value> = ["id", "decision", "raison", "bascule", "prix"].iter().map(|k| (k.to_string(), r[*k].clone())).collect();
        reponses.insert(texte(&r, "id").to_string(), Value::Object(garde));
        acceptees += 1;
    }
    let mut sortie = String::new();
    for c in &cartes {
        if let Some(r) = reponses.get(texte(c, "id")) {
            sortie.push_str(&r.to_string());
            sortie.push('\n');
        }
    }
    ecrire(&dossier.join("reponses.jsonl"), &sortie)?;
    Ok((acceptees, refus))
}

fn taux(lignes: &[&Value]) -> String {
    if lignes.is_empty() {
        return "—".into();
    }
    let achats = lignes.iter().filter(|r| texte(r, "decision") == "achete").count();
    format!("{:.0} %", 100.0 * achats as f64 / lignes.len() as f64)
}

fn mediane(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let m = v.len() / 2;
    if v.len() % 2 == 1 { v[m] } else { (v[m - 1] + v[m]) / 2.0 }
}

fn bilan(dossier: &Path) -> R<String> {
    let (cartes, reponses) = etat(dossier)?;
    let cible = lire_json(&dossier.join("cible.json"))?;
    let graine = lire_json(&dossier.join("graine.json"))?;
    let fusion: Vec<Value> = cartes
        .iter()
        .filter_map(|c| {
            let r = reponses.get(texte(c, "id"))?;
            let mut m = c.as_object()?.clone();
            m.extend(r.as_object()?.clone());
            Some(Value::Object(m))
        })
        .collect();
    let lignes: Vec<&Value> = fusion.iter().collect();
    if lignes.is_empty() {
        return refus("aucune réponse : lance les lots puis `ajoute`");
    }
    let compte = |d: &str| lignes.iter().filter(|r| texte(r, "decision") == d).count();
    let mut md = vec![
        format!("# Panel simulé : {}", texte(&cible, "projet")),
        String::new(),
        format!("**Simulation, pas un marché réel.** {} acheteurs simulés sur {} cartes (graine {}). À confirmer avec de vrais clients.",
            lignes.len(), cartes.len(), graine.get("graine").unwrap_or(&Value::Null)),
        String::new(),
        format!("Achat : {} · peut-être : {} · non : {}", taux(&lignes), compte("peut-etre"), compte("non")),
        String::new(),
    ];
    for (titre, cle) in [("Par segment", "segment"), ("Par comportement", "comportement"), ("Par doute", "objection")] {
        md.extend([format!("## {titre}"), String::new(), "| | acheteurs | achat |".into(), "|---|---|---|".into()]);
        let mut vus = Vec::new();
        for r in &lignes {
            if !vus.contains(&texte(r, cle)) {
                vus.push(texte(r, cle));
            }
        }
        for v in vus {
            let groupe: Vec<&Value> = lignes.iter().copied().filter(|r| texte(r, cle) == v).collect();
            md.push(format!("| {v} | {} | {} |", groupe.len(), taux(&groupe)));
        }
        md.push(String::new());
    }
    md.extend(["## Prix (Van Westendorp, médianes indicatives)".into(), String::new()]);
    let noms = ["trop bon marché, suspect", "bonne affaire", "cher mais envisageable", "trop cher"];
    for (k, nom) in PRIX.iter().zip(noms) {
        let valeurs = lignes.iter().filter_map(|r| r["prix"][*k].as_f64()).collect();
        md.push(format!("- {nom} : {}", mediane(valeurs)));
    }
    let ou_personne = |v: Vec<String>, defaut: &str| if v.is_empty() { vec![defaut.to_string()] } else { v };
    md.extend([String::new(), "## Pourquoi non, dans leurs mots".into(), String::new()]);
    md.extend(ou_personne(
        lignes.iter().filter(|r| texte(r, "decision") == "non")
            .map(|r| format!("- {} ({}) : {}", texte(r, "id"), texte(r, "segment"), texte(r, "raison"))).collect(),
        "- personne",
    ));
    md.extend([String::new(), "## Ce qui ferait basculer un non ou un peut-être".into(), String::new()]);
    md.extend(ou_personne(
        lignes.iter().filter(|r| texte(r, "decision") != "achete")
            .map(|r| format!("- {} : {}", texte(r, "id"), texte(r, "bascule"))).collect(),
        "- personne",
    ));
    md.extend([String::new(), "## À demander aux vrais clients".into(), String::new()]);
    let doutes: BTreeSet<&str> = lignes.iter().filter(|r| texte(r, "decision") != "achete").map(|r| texte(r, "objection")).collect();
    md.extend(ou_personne(
        doutes.iter().map(|d| format!("- « {d} » : est-ce un frein pour vous ?")).collect(),
        "- rien de bloquant n'est ressorti",
    ));
    let manquantes = cartes.len() - lignes.len();
    if manquantes > 0 {
        md.extend([String::new(), format!("{manquantes} carte(s) sans réponse valide, laissée(s) hors du décompte.")]);
    }
    Ok(md.join("\n") + "\n")
}

struct Args {
    commande: String,
    options: HashMap<String, String>,
}

fn lire_args() -> R<Args> {
    let mut it = std::env::args().skip(1);
    let commande = it.next().unwrap_or_default();
    let permises: &[&str] = match commande.as_str() {
        "distribue" => &["cible", "dossier", "n", "graine"],
        "ajoute" | "verifie" => &["dossier"],
        "bilan" => &["dossier", "sortie"],
        _ => return refus("commande attendue : distribue, ajoute, verifie ou bilan (--help)"),
    };
    let mut options = HashMap::new();
    while let Some(a) = it.next() {
        let (cle, valeur) = match a.strip_prefix("--").map(|c| c.split_once('=')) {
            Some(Some((c, v))) => (c.to_string(), v.to_string()),
            Some(None) => (a[2..].to_string(), it.next().ok_or_else(|| Refus(format!("{a} attend une valeur")))?),
            None => return refus(format!("argument inattendu : {a}")),
        };
        if !permises.contains(&cle.as_str()) {
            return refus(format!("option inconnue pour {commande} : --{cle}"));
        }
        options.insert(cle, valeur);
    }
    let obligatoires: &[&str] = if commande == "distribue" { &["cible", "dossier"] } else { &["dossier"] };
    if let Some(m) = obligatoires.iter().find(|k| !options.contains_key(**k)) {
        return refus(format!("--{m} manque"));
    }
    Ok(Args { commande, options })
}

fn entier<T: std::str::FromStr>(o: &HashMap<String, String>, cle: &str, defaut: T) -> R<T> {
    o.get(cle).map_or(Ok(defaut), |v| v.parse().map_err(|_| Refus(format!("--{cle} : nombre entier attendu"))))
}

fn lance() -> R<u8> {
    let a = lire_args()?;
    let dossier = PathBuf::from(&a.options["dossier"]);
    match a.commande.as_str() {
        "distribue" => {
            let n: usize = entier(&a.options, "n", 20)?;
            let graine: i64 = entier(&a.options, "graine", 7)?;
            let cible = lire_json(Path::new(&a.options["cible"]))?;
            let cartes = distribue(&cible, n, graine as u64)?;
            let lots_dir = dossier.join("lots");
            fs::create_dir_all(&lots_dir).map_err(|e| Refus(format!("{} : {e}", lots_dir.display())))?;
            let joli = |v: &Value| serde_json::to_string_pretty(v).unwrap_or_default();
            ecrire(&dossier.join("cible.json"), &joli(&cible))?;
            ecrire(&dossier.join("graine.json"), &json!({"graine": graine, "n": n}).to_string())?;
            ecrire(&dossier.join("cartes.json"), &joli(&Value::Array(cartes.clone())))?;
            ecrire(&dossier.join("reponses.jsonl"), "")?;
            let lots: Vec<&[Value]> = cartes.chunks(LOT).collect();
            for (i, lot) in lots.iter().enumerate() {
                ecrire(&lots_dir.join(format!("lot-{:02}.md", i + 1)), &brief(&cible, lot, i + 1, lots.len()))?;
            }
            println!("{} cartes, {} lot(s) dans {}", cartes.len(), lots.len(), lots_dir.display());
            Ok(0)
        }
        "ajoute" => {
            let mut entree = String::new();
            std::io::stdin().read_to_string(&mut entree).map_err(|e| Refus(format!("entrée standard illisible : {e}")))?;
            let (ok, refus) = ajoute(&dossier, &entree)?;
            println!("{ok} réponse(s) rangée(s)");
            for r in &refus {
                println!("REFUS {r}");
            }
            Ok(u8::from(!refus.is_empty()))
        }
        "verifie" => {
            let (cartes, reponses) = etat(&dossier)?;
            let manque: Vec<&str> = cartes.iter().map(|c| texte(c, "id")).filter(|id| !reponses.contains_key(*id)).collect();
            let suite = if manque.is_empty() { String::new() } else { format!(" ; manquent : {}", manque.join(", ")) };
            println!("{}/{} réponses{suite}", cartes.len() - manque.len(), cartes.len());
            Ok(u8::from(!manque.is_empty()))
        }
        _ => {
            let md = bilan(&dossier)?;
            match a.options.get("sortie") {
                Some(s) => {
                    ecrire(Path::new(s), &md)?;
                    println!("bilan écrit : {s}");
                }
                None => print!("{md}"),
            }
            Ok(0)
        }
    }
}

fn main() -> ExitCode {
    if std::env::args().skip(1).any(|a| a == "-h" || a == "--help") || std::env::args().len() == 1 {
        println!("{AIDE}");
        return ExitCode::SUCCESS;
    }
    match lance() {
        Ok(code) => ExitCode::from(code),
        Err(Refus(m)) => {
            eprintln!("refusé : {m}");
            ExitCode::from(2)
        }
    }
}
