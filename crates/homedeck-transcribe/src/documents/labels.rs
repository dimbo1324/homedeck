use crate::model::DocumentLanguage;

/// Every label inside a document, in the document language. The Russian strings are the
/// standalone tool's, word for word.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Labels(pub(crate) DocumentLanguage);

impl Labels {
    fn pick(self, english: &'static str, russian: &'static str) -> &'static str {
        match self.0 {
            DocumentLanguage::En => english,
            DocumentLanguage::Ru => russian,
        }
    }

    pub(crate) fn title(self, name: &str) -> String {
        format!("{}: {name}", self.pick("Transcript", "Транскрипт"))
    }

    pub(crate) fn file(self) -> &'static str {
        self.pick("File", "Файл")
    }

    pub(crate) fn duration(self) -> &'static str {
        self.pick("Duration", "Длительность")
    }

    pub(crate) fn language(self) -> &'static str {
        self.pick("Language", "Язык")
    }

    pub(crate) fn model(self) -> &'static str {
        self.pick("Model", "Модель")
    }

    pub(crate) fn speakers(self) -> &'static str {
        self.pick("Speakers", "Говорящие")
    }

    pub(crate) fn made(self) -> &'static str {
        self.pick("Transcribed", "Распознано")
    }

    pub(crate) fn made_value(self, finished: &str, elapsed: Option<&str>) -> String {
        match elapsed {
            Some(elapsed) => match self.0 {
                DocumentLanguage::En => format!("{finished} (UTC), in {elapsed}"),
                DocumentLanguage::Ru => format!("{finished} (UTC), за {elapsed}"),
            },
            None => format!("{finished} (UTC)"),
        }
    }

    pub(crate) fn speaker(self, number: u32) -> String {
        format!("{} {number}", self.pick("Speaker", "Спикер"))
    }

    pub(crate) fn speaker_time(self, speaker: &str, time: &str) -> String {
        format!("{speaker} — {time}")
    }

    pub(crate) fn no_speakers(self) -> &'static str {
        self.pick("not separated", "не разделялись")
    }

    pub(crate) fn note(self) -> &'static str {
        self.pick(
            "\"Speaker N\" is a voice the program told apart by itself; it does not know names. Times are from the start of the recording.",
            "«Спикер N» — голос, который программа отличила сама; имён она не знает. Время — от начала записи.",
        )
    }

    pub(crate) fn pdf_kind(self) -> &'static str {
        self.pick("Transcript", "Транскрипт")
    }

    pub(crate) fn pdf_speakers(self) -> &'static str {
        self.pick("Speakers", "Говорящие")
    }

    pub(crate) fn pdf_share(self, time: &str, percent: i64) -> String {
        format!("{time} · {percent}%")
    }
}
