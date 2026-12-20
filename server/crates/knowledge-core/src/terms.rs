//! Terms for the streaming counters (spec §6.8): word n-grams of one to three words, after
//! folding and without stop words, numbers and links. A bigram or trigram is kept only when
//! it neither starts nor ends with a stop word ("счёт в банке" survives, "в банке" does not).

use std::collections::HashSet;
use std::sync::OnceLock;

pub const MAX_N: usize = 3;
const MIN_WORD_CHARS: usize = 2;

/// Stop words of the three languages, as search keys (folded: no accents, `ё` as `е`).
const STOP_RU: &str = "и в во не что он на я с со как а то все она так его но да ты к у же вы за бы по только ее мне было вот от меня еще нет о из ему теперь когда даже ну вдруг ли если уже или ни быть был него до вас нибудь опять уж вам ведь там потом себя ничего ей может они тут где есть надо ней для мы тебя их чем была сам чтоб без будто чего раз тоже себе под будет ж тогда кто этот того потому этого какой совсем ним здесь этом один почти мой тем чтобы нее сейчас были куда зачем всех никогда можно при наконец два об другой хоть после над больше тот через эти нас про всего них какая много разве три эту моя впрочем хорошо свою этой перед иногда лучше чуть том нельзя такой им более всегда конечно всю между это вообще просто очень спасибо пожалуйста привет кто-то";
const STOP_ES: &str = "de la que el en y a los del se las por un para con no una su al lo como mas pero sus le ya o este si porque esta entre cuando muy sin sobre tambien me hasta hay donde quien desde todo nos durante todos uno les ni contra otros ese eso ante ellos e esto mi antes algunos que unos yo otro otras otra el tanto esa estos mucho quienes nada muchos cual poco ella estar estas algunas algo nosotros mis tu te ti tus ellas nosotras vosotros vosotras os mio mia mios mias tuyo tuya suyo suya nuestro nuestra vuestro es son fue era hola gracias saludos buenas buenos dias";
const STOP_EN: &str = "a an the and or but if then else of to in on at by for with about against between into through during before after above below from up down out off over under again further once here there when where why how all any both each few more most other some such no nor not only own same so than too very can will just don should now i me my we our you your he him his she her it its they them their what which who whom this that these those am is are was were be been being have has had having do does did doing would could ought hi hello thanks thank please";

fn stop_words() -> &'static HashSet<&'static str> {
    static STOP: OnceLock<HashSet<&'static str>> = OnceLock::new();
    STOP.get_or_init(|| {
        STOP_RU
            .split_whitespace()
            .chain(STOP_ES.split_whitespace())
            .chain(STOP_EN.split_whitespace())
            .collect()
    })
}

pub fn is_stop_word(word: &str) -> bool {
    stop_words().contains(word)
}

/// The words of a text that may start or end a term.
pub fn words(text: &str) -> Vec<String> {
    crate::text::search_key(text)
        .split_whitespace()
        .filter(|token| !crate::urls::looks_like_url(token))
        .map(|token| {
            token
                .trim_matches(|c: char| !c.is_alphanumeric())
                .to_string()
        })
        .filter(|word| word.chars().count() >= MIN_WORD_CHARS)
        .filter(|word| !word.chars().all(|c| c.is_ascii_digit()))
        .collect()
}

/// Every term of a text: n-grams of 1..=[`MAX_N`] words, each counted once per text.
pub fn terms(text: &str) -> Vec<String> {
    let words = words(text);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for n in 1..=MAX_N {
        for window in words.windows(n) {
            let first = window[0].as_str();
            let last = window[n - 1].as_str();
            if is_stop_word(first) || is_stop_word(last) {
                continue;
            }
            let term = window.join(" ");
            if seen.insert(term.clone()) {
                out.push(term);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests;
