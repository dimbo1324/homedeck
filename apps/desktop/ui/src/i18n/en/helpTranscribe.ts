// Help topics of the Transcription module: one per slide and one for each choice that
// needs an explanation.
export const helpTranscribeEn = {
  "help.slide.transcribe.files.short": "Choose recordings and how to transcribe them.",
  "help.slide.transcribe.files.body":
    "Add audio or video files, a folder, or drop them on the window. Pick the language, the model and the formats, then press Start. Everything runs on this computer: the recordings never leave it.",

  "help.slide.transcribe.console.short": "Watch the run as it happens.",
  "help.slide.transcribe.console.body":
    "The bar shows every file as a segment. Each file goes through the steps from extracting the audio to writing the documents. The log lists what the engine reports, and the resources panel shows how hard the computer is working. You can cancel at any time; documents already written are kept.",

  "help.slide.transcribe.result.short": "Where the documents are, and how each file went.",
  "help.slide.transcribe.result.body":
    "The result folder holds one subfolder per recording. Open a document directly or show its folder. Files that failed or were skipped say why, and warnings tell you what was done differently from what you asked.",

  "help.slide.transcribe.components.short": "The tools, models and updates this module uses.",
  "help.slide.transcribe.components.body":
    "Here you see where the tools live, which engine builds and models are installed, and what is missing. You can check for updates, add a model of your own, roll back an update, and compare models on a short fragment.",

  "help.transcribe.files.short": "Recordings are read in place and never changed.",
  "help.transcribe.files.body":
    "Files you add stay where they are; the documents go to a new folder. A file that cannot be used, for example because it has no audio or is too long, is marked and left out of the run. Each file can have its own language.",

  "help.transcribe.language.short": "The language spoken in the recording.",
  "help.transcribe.language.body":
    "The five most common languages come first, then the other languages that your installed models cover. For any other language type its two-letter code. A model that does not know the language is not offered.",

  "help.transcribe.model.short": "Automatic picks the best installed model for the language.",
  "help.transcribe.model.body":
    "With Automatic, the model you chose for this language in Components is used, or else the best installed one. Choose a model here to use it for this run only.",

  "help.transcribe.speakers.short": "Tells who speaks when.",
  "help.transcribe.speakers.body":
    "Automatic finds the number of speakers itself, up to the limit you give. Exactly uses the number you know. Off writes the text without labelling speakers, which is faster.",

  "help.transcribe.speech.short": "Which parts of the recording are treated as speech.",
  "help.transcribe.speech.body":
    "Before recognising, the engine looks for speech and recognises only what it finds, so a phrase it misses is missing from the text. If phrases drop out, choose Sensitive, or Off to read the whole recording. If music or noise turns into invented words, choose Strict.",

  "help.transcribe.cleanAudio.short": "Prepares the sound for speech before recognition.",
  "help.transcribe.cleanAudio.body":
    "ffmpeg filters the audio before the engine hears it: low rumble and high hiss are cut, steady background noise is reduced and quiet passages are made louder. It helps with quiet dialogue and noisy rooms. It does not remove music. The recording itself is never changed.",

  "help.transcribe.device.short":
    "The graphics card is tried first, the processor is the fallback.",
  "help.transcribe.device.body":
    "With the first choice a file that fails on the graphics card is repeated on the processor, and the result says so. Processor only never touches the graphics card, which is slower but steadier.",

  "help.transcribe.hotwords.short": "Names and terms the model should favour.",
  "help.transcribe.hotwords.body":
    "A text file with one word or name per line. Only models that accept hotwords use it; for the others it is ignored and the result carries a warning.",

  "help.transcribe.formats.short": "Which documents to write for each recording.",
  "help.transcribe.formats.body":
    "Markdown and text are readable transcripts. PDF needs a browser already installed on this computer. JSON keeps every segment with its times for other programs. At least one format stays selected.",

  "help.transcribe.parallel.short": "How many files are processed at once.",
  "help.transcribe.parallel.body":
    "More jobs finish a long list sooner, but every job loads its own copy of the model into memory. The forecast shows the memory the run needs and what is free. If it does not fit, lower the number, or the computer may slow down.",

  "help.transcribe.destination.short": "The folder that will hold the results.",
  "help.transcribe.destination.body":
    "A new folder with the date is created inside the folder you choose, and one subfolder per recording inside it. The Desktop is used unless you pick another place. Recordings are never written to.",

  "help.transcribe.toolsFolder.short": "Where engines, models and other tools are kept.",
  "help.transcribe.toolsFolder.body":
    "The path must use Latin characters only, because the engine cannot open other paths. You can point to a folder of your own; resetting returns to the default location.",

  "help.transcribe.engines.short": "The programs that do the recognition.",
  "help.transcribe.engines.body":
    "A build for the graphics card and a build for the processor. A build managed by homedeck can be updated and rolled back; your own build is only used, never changed.",

  "help.transcribe.layers.short": "Built in, downloaded, or yours.",
  "help.transcribe.layers.body":
    "The catalog has three layers. Built in comes with homedeck. Downloaded is added when you update the catalog. Yours holds the models you added by hand and the only layer you can remove entries from. A later layer overrides an earlier one with the same identifier.",

  "help.transcribe.updates.short": "The only network use of this module, on a button.",
  "help.transcribe.updates.body":
    "Pressing Check for updates contacts GitHub for the engine and Hugging Face for models and the catalog, and nothing else. No file of yours is sent. Every download is verified against its checksum and tested before it replaces anything, and the previous version is kept so you can roll back.",

  "help.transcribe.add.short": "Add a model that the catalog does not list.",
  "help.transcribe.add.body":
    "Give the identifier, the repository and the file name on Hugging Face. The entry goes to your own layer; the file is downloaded on the next update. A checksum is optional but protects against a damaged download.",

  "help.transcribe.prefs.short": "The model used for each language.",
  "help.transcribe.prefs.body":
    "Shows the model that will be used when you leave the model on Automatic. Your own choice, made after comparing models, wins over the automatic one; reset it to go back.",

  "help.transcribe.compare.short": "Try several models on the same short fragment.",
  "help.transcribe.compare.body":
    "Choose a recording, a language, where to start and how long the fragment is. Each selected model transcribes it, and you see the time, the speed and the text side by side. Use for this language remembers your choice.",
} as const;
