//! A text's words, as the map counts them: which are the same word, which say nothing.
//!
//! **One word, whatever its ending.** `recette`, `Recettes` and `RECETTE` are one word. No grammar of
//! any language is known here: a word loses its plural and what comes after its first letters
//! (`KEPT`), which finds nearly as many kinships as a real grammar in the languages of Europe, in all of
//! them at once, in a vault that mixes them, and even between them (`démocratie`, `democracy`).
//!
//! **Accents.** People drop them in haste, so a long word is compared without them. A short one keeps
//! them: `jeûne` isn't `jeune`, nor `pêche` `péché`.
//!
//! **Languages without spaces.** A run of Chinese characters, of Thai, of Korean, is cut in pairs of
//! characters that overlap, the usual way to search such texts without a dictionary; a run of
//! katakana is one word, and hiragana, mostly grammar, is left out.

use std::collections::HashSet;
use std::sync::OnceLock;

use unicode_normalization::UnicodeNormalization;

/// Letters of a word that count (after its plural is gone).
const KEPT: usize = 6;
/// Letters from which a word is compared without its accents.
const FOLDED_FROM: usize = 6;
/// Longest word kept, in characters: beyond, it is a key, a hash, a path.
const LONGEST: usize = 40;

/// A word reduced to what tells it from others, as a number: two in a vault of a million words have
/// about one chance in forty million to be mistaken for each other.
pub type Key = u64;

/// How a character takes part in words.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Written with spaces between words.
    Letter,
    /// Written without: cut in pairs.
    Unspaced,
    /// Katakana: a run is one word, foreign or a name.
    Katakana,
    /// Not in a word.
    Break,
}

fn kind(c: char) -> Kind {
    match c {
        'a'..='z' | 'A'..='Z' | '0'..='9' => Kind::Letter,
        '\u{0}'..='\u{7f}' => Kind::Break,
        '\u{30a1}'..='\u{30fa}' | '\u{30fc}' => Kind::Katakana,
        '\u{3041}'..='\u{309f}' | '\u{30fb}' => Kind::Break,
        '\u{0e01}'..='\u{0eff}' | '\u{1000}'..='\u{109f}' | '\u{1780}'..='\u{17ff}' => Kind::Unspaced,
        '\u{3400}'..='\u{9fff}' | '\u{ac00}'..='\u{d7a3}' | '\u{f900}'..='\u{faff}' | '\u{20000}'..='\u{3ffff}' => {
            Kind::Unspaced
        }
        // Accents written apart from their letter (a Mac's file names).
        '\u{300}'..='\u{36f}' => Kind::Letter,
        c if c.is_alphanumeric() => Kind::Letter,
        _ => Kind::Break,
    }
}

/// FNV-1a, then mixed: neighbours in spelling are strangers in number.
pub(crate) fn hash(text: &str) -> Key {
    let h = text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    mix(h)
}

/// SplitMix64's finish.
pub(crate) fn mix(z: u64) -> u64 {
    let z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// A word in small letters, its accents joined to their letters.
fn lower(word: &str) -> String {
    if word.is_ascii() { word.to_ascii_lowercase() } else { word.to_lowercase().nfc().collect() }
}

/// `word` (in small letters) without accents, its joined letters apart.
fn unaccented(word: &str) -> String {
    if word.is_ascii() {
        return word.to_string();
    }
    let mut out = String::with_capacity(word.len());
    for c in word.nfd().filter(|c| !('\u{300}'..='\u{36f}').contains(c)) {
        match c {
            'œ' => out.push_str("oe"),
            'æ' => out.push_str("ae"),
            'ß' => out.push_str("ss"),
            'ø' => out.push('o'),
            'ł' => out.push('l'),
            c => out.push(c),
        }
    }
    out
}

/// A plural's singular, near enough: `recettes`, `gâteaux`, `journaux`, `batteries`.
fn singular(word: &str) -> String {
    let cut = |n: usize| word.get(..word.len().saturating_sub(n)).unwrap_or(word);
    if word.chars().count() <= 3 {
        word.to_string()
    } else if word.ends_with("eaux") || word.ends_with("eux") || word.ends_with("oux") {
        cut(1).to_string()
    } else if word.ends_with("aux") {
        format!("{}al", cut(3))
    } else if word.ends_with('s') && !word.ends_with("ss") && !word.ends_with("us") && !word.ends_with("is") {
        cut(1).to_string()
    } else {
        word.to_string()
    }
}

/// What a word written `word` is counted as; `None` when it says nothing (a number, `the`, `des`).
pub fn key(word: &str) -> Option<Key> {
    if !word.chars().any(char::is_alphabetic) {
        return None;
    }
    let small = lower(word);
    let count = small.chars().count();
    // Two letters are grammar, or an abbreviation when they are capitals (`IA`, `UE`).
    let short = count < 2 || (count == 2 && !word.chars().all(char::is_uppercase));
    if short || count > LONGEST || stopped().contains(small.as_str()) {
        return None;
    }
    let plain = if count >= FOLDED_FROM { unaccented(&small) } else { small };
    let stem: String = singular(&plain).chars().take(KEPT).collect();
    Some(hash(&stem))
}

/// Each word of `text` that says something, as written, with what it is counted as.
pub fn each<'a>(text: &'a str, mut found: impl FnMut(&'a str, Key)) {
    let mut start = 0;
    let mut within = Kind::Break;
    for (at, c) in text.char_indices().chain([(text.len(), ' ')]) {
        let now = kind(c);
        if now == within {
            continue;
        }
        let run = text.get(start..at).unwrap_or("");
        match within {
            Kind::Letter | Kind::Katakana => {
                if let Some(k) = key(run) {
                    found(run, k);
                }
            }
            Kind::Unspaced => pairs(run, &mut found),
            Kind::Break => {}
        }
        (start, within) = (at, now);
    }
}

/// The overlapping pairs of characters of a run written without spaces.
fn pairs<'a>(run: &'a str, found: &mut impl FnMut(&'a str, Key)) {
    let ends = run.char_indices().map(|(i, c)| (i, i + c.len_utf8()));
    let mut before: Option<usize> = None;
    for (start, end) in ends {
        if let Some(pair) = before.and_then(|b| run.get(b..end)) {
            found(pair, hash(pair));
        }
        before = Some(start);
    }
}

/// The words that hold sentences together and say nothing of their subject, as written in small
/// letters, in the languages the most written in Latin letters. In the others, those words are
/// found by being everywhere ([`crate::weigh`]).
fn stopped() -> &'static HashSet<&'static str> {
    static STOPPED: OnceLock<HashSet<&'static str>> = OnceLock::new();
    STOPPED.get_or_init(|| STOP_WORDS.iter().flat_map(|l| l.split_whitespace()).collect())
}

/// French, English, Spanish, Portuguese, German, Italian, Dutch; then the days and the months, which
/// would gather a journal's notes by season.
const STOP_WORDS: [&str; 9] = [
    "à afin ai aie aient aies ailleurs ainsi ait alors après as assez attendu au aucun aucune aujourd aujourd'hui auquel aura aurai auraient aurais aurait auras aurez auriez aurons auront aussi autre autres aux auxquelles auxquels avaient avais avait avant avec avez aviez avoir avons ayant ayez ayons bah bas beaucoup bien bon bonne car ce ceci cela celle celles celui cependant certain certaine certaines certains ces cet cette ceux chacun chacune chaque chez ci comme comment contre côté da dans davantage de debout dedans dehors déjà delà depuis dernier dernière derrière des dès desquelles desquels dessous dessus deux devant devoir devra devrait dire dit dite dits divers dix doit doivent donc dont du duquel durant durée eh elle elles en encore enfin ensuite entre envers environ es est et étaient étais était étant été êtes étiez être eu eue eues eurent eus eut eux façon faire fais faisait fait faite faites fallait falloir faut fera font fois fort furent fus fut hélas hier hors hui ici il ils jamais je jusqu jusque la là laquelle le lequel les lesquelles lesquels leur leurs loin lors lorsqu lorsque lui ma maintenant mais malgré me même mêmes mes met mettre mien mienne mieux moi moins mon nas ne néanmoins ni non nos notamment notre nôtre nous nouveau nouvelle nouveaux nouvelles nul nulle on ont or ou où oui outre par parce parfois parmi part partout pas passé pendant peu peut peuvent peux plus plusieurs plutôt point pour pourquoi pourra pourrait pouvait pouvoir premier première près presque prendre pu puis puisqu puisque qu quand quant quatre que quel quelle quelles quelqu quelque quelques quels qui quoi quoique rien sa sais sait sans sauf se selon sera serai seraient serais serait seras serez seriez serons seront ses seul seule seulement si sien sienne sinon six soi soient sois soit sommes son sont soudain sous souvent soyez soyons suis suite suivant sur surtout ta tandis tant te tel telle tellement telles tels tes toi ton toujours tous tout toute toutefois toutes très trois trop tu un une unes uns va vais vas vers veut veux voici voilà voir voire vont vos votre vôtre vous vraiment vu y permet permettre petit petite petits petites grand grande grands grandes besoin chose choses manière trouver trouve utiliser utilise falloir savoir venir aller vient viennent également simplement",
    "a about above across actually after again against ago ain all almost alone along already also although always am among an and another any anybody anyone anything anyway anywhere are aren around as ask at away back be became because become becomes been before behind being below beside besides best better between beyond both but by came can cannot can't come comes could couldn did didn different do does doesn doing don done down during each either else enough etc even ever every everybody everyone everything everywhere except far few first five for four from further gave get gets getting give given gives go goes going gone good got great had hadn has hasn have haven having he hence her here hers herself him himself his how however i if ii in indeed instead into is isn it its itself just keep kept knew know known last later least less let like likely little ll long look looked looking lot made main make makes making many may maybe me mean means might mightn mine more most much must mustn my myself near need needs neither never new next no nobody none nor not nothing now of off often on once one ones only onto or other others otherwise our ours ourselves out over own per perhaps please put quite rather re really right said same saw say says second see seem seems seen several shall shan she should shouldn since six so some somebody someone something sometimes somewhere soon still such take taken takes than that the their theirs them themselves then there therefore these they thing things think third this those though three through throughout thus till to today together told too took toward towards tried tries try trying two under unless until up upon us use used uses using usually ve very via want wants was wasn way we well went were weren what whatever when whenever where whereas wherever whether which while who whoever whole whom whose why will with within without won would wouldn yes yet you your yours yourself yourselves",
    "al algo algún alguna algunas alguno algunos ambos ante antes aquel aquella aquellas aquellos aquí así aún aunque bajo cada casi como con contra cosa cosas cual cuales cualquier cuando cuándo cuanto de del desde después donde dónde dos el él ella ellas ellos en entonces entre era eran eres es esa esas ese eso esos esta está estaba están estar estas este esto estos fue fueron ha había hace hacer hacia han hasta hay hemos incluso la las le les lo los luego más me menos mi mí mientras mis mismo misma mucho mucha muchos muchas muy nada ni ningún ninguna no nos nosotros nuestra nuestro nuevo nueva nunca o os otra otras otro otros para pero poco podemos poder por porque primero puede pueden pues qué que quien quién se sea ser si sí sido siempre sin sino sobre solo sólo son soy su sus también tampoco tan tanto te tener tengo ti tiene tienen toda todas todavía todo todos tras tu tú tus un una unas uno unos usted ustedes ya yo",
    "à ainda algo alguém algum alguma algumas alguns ao aos apenas aquela aquelas aquele aqueles aquilo as às até cada coisa coisas com como contra da das de dela dele deles depois desde dessa desse desta deste do dos duas e é ela elas ele eles em enquanto então entre era eram essa essas esse esses esta está estamos estão estar estas estava este estes eu faz fazer foi for foram há isso isto já lá lhe mais mas me mesma mesmo meu meus minha muita muitas muito muitos na não nas nem nenhum no nos nós nossa nosso nova novo num numa o onde os ou outra outras outro outros para pela pelas pelo pelos pode podem pois por porque quais qual quando quanto que quem são se seja sem sempre ser seu seus sob sobre sua suas também tão tem têm tenho ter teve tinha toda todas todo todos tu tua tudo um uma umas uns vai você vocês",
    "ab aber alle allem allen aller alles als also am an andere anderen anderer anderes auch auf aus bei beim bereits bin bis bist da dabei dadurch dafür dagegen daher damit danach dann daran darauf darf darum das dass dein deine dem den denn der deren des deshalb dessen dich die dies diese diesem diesen dieser dieses dir doch dort du durch ein eine einem einen einer eines einige einmal er es etwa etwas euch euer für ganz gar gegen geht gibt habe haben hat hatte hatten hier hin hinter ich ihm ihn ihnen ihr ihre ihrem ihren ihrer im immer in ins ist ja jede jedem jeden jeder jedes jedoch jetzt kann kannst kein keine keinen können könnte machen macht man manche mehr mein meine meinen meiner mich mir mit muss müssen nach nicht nichts noch nun nur ob oder ohne sehr sein seine seinem seinen seiner seit selbst sich sie sind so sogar solche soll sollte sollten sondern sonst über um und uns unser unsere unter viel viele vom von vor während war waren warum was weil weiter welche welcher wenn wer werde werden wie wieder will wir wird wo wurde wurden zu zum zur zwei zwischen",
    "abbiamo ad agli ai al alcune alcuni alla alle allo allora altra altre altri altro anche ancora anni avere aveva bene c'è che chi ci ciò coi col come con contro cosa così cui da dagli dai dal dalla dalle dallo degli dei del della delle dello dentro di dopo dove due e è ed era erano essere fare fatto fino fra già gli ha hai hanno ho il in io l la le lei li lo loro lui ma me mentre mi mia mie miei mio molta molte molti molto ne negli nei nel nella nelle nello noi non nostra nostro nuova nuovo ogni oppure ora perché per più può poi poco prima proprio quale quali quando quanto quasi quella quelle quelli quello questa queste questi questo qui se sei sempre senza si sia siamo sono sopra sotto sta stata stati stato stesso su sua sue sugli sui sul sulla sulle suo suoi tra troppo tu tua tutta tutte tutti tutto un una uno vi voi volta",
    "aan al alle alleen als altijd andere bij daar dan dat de deze die dit doen door dus een eens en er geen had hebben heeft heel hem het hier hij hoe hun iets ik in is ja je jij kan kunnen maar meer men met mij mijn moet moeten na naar niet niets nog nu of om omdat onder ons onze ook op over te tegen toch toen tot uit uw van veel voor waar wanneer want waren was wat we welke werd wie wij wil worden wordt zal ze zeer zelf zich zij zijn zo zonder zou",
    "lundi mardi mercredi jeudi vendredi samedi dimanche janvier février mars avril mai juin juillet août septembre octobre novembre décembre monday tuesday wednesday thursday friday saturday sunday january february march april june july august september october november december lunes martes miércoles jueves viernes sábado domingo enero febrero marzo abril mayo junio julio agosto septiembre octubre noviembre diciembre montag dienstag mittwoch donnerstag freitag samstag sonntag januar februar märz mai juni juli oktober dezember lunedì martedì mercoledì giovedì venerdì sabato domenica gennaio febbraio aprile maggio giugno luglio settembre ottobre dicembre segunda terça quarta quinta sexta janeiro fevereiro março maio junho julho setembro outubro dezembro",
    "note notes todo tag tags jour jours journée semaine semaines mois année années an ans heure heures minute minutes matin soir hier demain day days week weeks month months year years hour hours morning evening tonight yesterday tomorrow time times temps",
];

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> Vec<&str> {
        let mut out = Vec::new();
        each(text, |w, _| out.push(w));
        out
    }

    #[test]
    fn what_says_nothing_is_left_out() {
        assert_eq!(words("L’école d'été, qu'elle aujourd'hui n'aime pas"), ["école", "aime"]);
        assert_eq!(words("I don't know the baker's oven, 12 loaves in 2026"), ["baker", "oven", "loaves"]);
        assert_eq!(words("Une IA, un os, l'UE"), ["IA", "UE"]);
        assert_eq!(words(""), Vec::<&str>::new());
    }

    #[test]
    fn a_word_is_the_same_whatever_its_ending() {
        for (a, b) in [
            ("recette", "Recettes"),
            ("GATEAUX", "gâteau"),
            ("journaux", "journal"),
            ("réunion", "reunion"),
            ("démocratie", "democracy"),
            ("e\u{301}cole", "école"),
            ("planet", "planets"),
        ] {
            assert_eq!(key(a), key(b), "{a} {b}");
        }
        for (a, b) in [("jeûne", "jeune"), ("pêche", "péché"), ("poison", "poisson")] {
            assert_ne!(key(a), key(b), "{a} {b}");
        }
    }

    #[test]
    fn languages_without_spaces_are_cut_in_pairs() {
        assert_eq!(words("東京都のラーメン"), ["東京", "京都", "ラーメン"]);
        assert_eq!(words("机器学习 rust"), ["机器", "器学", "学习", "rust"]);
        assert_eq!(words("학교 a").len(), 1);
    }

    proptest::proptest! {
        #[test]
        fn any_text_can_be_read(text in ".*") {
            each(&text, |w, _| assert!(!w.is_empty()));
        }
    }
}
