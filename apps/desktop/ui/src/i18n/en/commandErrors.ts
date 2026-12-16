export const commandErrorsEn = {
  "error.no_project": "Choose a project folder first.",
  "error.cannot_open_project": "The project folder cannot be opened.",
  "error.not_a_folder": "That path is not a folder.",
  "error.no_folder": "Choose a folder first.",
  "error.not_absolute": "The path must be absolute.",
  "error.no_destination": "Choose a destination folder first.",
  "error.no_output_file": "Choose an output file first.",
  "error.output_not_absolute": "The output file path must be absolute.",
  "error.output_is_folder": "That path is a folder; choose a file name to save into.",
  "error.output_not_a_file": "That path does not name a file.",
  "error.output_parent_not_a_folder": "The folder for the output file cannot be created.",
  "error.inside_source":
    "The destination lies inside the project being exported. An export never writes into the source folder.",
  "error.no_result": "There is no export result to open.",
  "error.result_missing": "The export result is no longer where it was recorded.",
  "error.not_our_export": "This is not an export that homedeck produced, so it will not be opened.",
  "error.profile_missing":
    "This export has no project passport; the run may have been cancelled before it was written.",
  "error.report_missing": "This report was not generated for this export.",
  "error.outside_bundle": "The file lies outside the extracted bundle and will not be opened.",
  "error.unknown_agent": "That agent is not known.",
  "error.no_key": "No key was given.",
  "error.no_models": "This provider lists no models; choose one yourself.",
  "error.unknown_preset": "That preset does not exist.",
  "error.unknown_profile": "That profile does not exist.",
  "error.invalid_port": "That is not a valid port number (1 to 65535).",
  "error.no_default_folder": "No default folder to save into could be found.",
  "error.no_window": "The main window is not open.",
  "error.cancelled": "The operation was cancelled.",
  "error.not_found": "The file or folder was not found.",
  "error.permission_denied": "The operating system refused: access denied.",
  "error.no_app_directories": "No folder for application data could be determined on this system.",
  "error.invalid_json": "A settings file is not valid JSON.",
  "error.run_not_found": "That export run is not in the history.",
  "error.runs_different_projects":
    "These runs exported different projects; only two exports of one project can be compared.",
  "error.run_without_snapshot":
    "One of these runs recorded no snapshot (it failed or was cancelled), so there is nothing to compare.",
  "error.single_file_too_large":
    "The single file is too large; save it to a file instead, or narrow what it holds.",
  "error.stopped_unexpectedly": "The operation stopped unexpectedly.",
  "error.root_is_link": "That path is a link; choose the folder it points to instead.",
  "error.administrator_declined":
    "The run needs administrator rights and was asked not to continue without them.",
  "error.no_stored_key": "No API key is stored for this provider.",
  "error.unknown_provider": "That provider is not supported.",
  "error.ai_disabled": "The AI integration is switched off in settings.",
  "error.ai_critical_findings":
    "The bundle contains critical security findings. Export again with a stricter safety mode, or send anyway only after checking each one.",
  "error.ai_empty_context": "The bundle has no AI context to send.",
  "error.rar_tool_missing":
    "RAR needs the RARLAB command-line tool: install WinRAR, or point HOMEDECK_RAR at the executable. Zip and 7z need nothing.",
  "error.archive_encrypted":
    "The archive is encrypted; homedeck does not ask for archive passwords.",
  "error.archive_too_large":
    "The archive expands past the allowed size, so extraction was stopped.",
  "error.zero_split_limit": "The split limit must be at least one token.",
  "error.no_inputs": "Choose at least one file or folder first.",
  "error.bad_language": "That language code is not valid; use two letters, such as en or ru.",
  "error.unknown_model": "That model is not in the catalog.",
  "error.model_no_language": "The chosen model does not support this language.",
  "error.model_incompatible":
    "The installed transcription engine cannot run the chosen model. Update the engine or choose another model.",
  "error.no_model_for_language": "No installed model covers this language.",
  "error.model_not_installed": "The chosen model is not installed.",
  "error.engine_missing": "The recognition engine is not installed.",
  "error.ffmpeg_missing": "ffmpeg is not installed, so audio cannot be extracted.",
  "error.companion_missing":
    "A companion model (speech detection or speaker separation) is missing.",
  "error.non_ascii_tools":
    "The tools folder path contains non-Latin characters, which the engine cannot open. Choose a folder with a Latin-only path.",
  "error.destination": "The destination folder cannot be used.",
  "error.bad_parallel": "The number of parallel jobs must be from 1 to 10.",
  "error.hotwords_missing": "The hotwords file was not found.",
  "error.io": "A file operation failed.",
  "error.host_not_allowed": "The update source is not on the list of allowed sites.",
  "error.network": "The network request failed. Check the connection and try again.",
  "error.http_status": "The server answered with an error.",
  "error.bad_metadata": "The server's answer could not be understood.",
  "error.checksum_mismatch": "The downloaded file does not match its checksum and was discarded.",
  "error.no_checksum": "The source gives no checksum, so the download cannot be verified.",
  "error.no_asset": "The release has no build for this system.",
  "error.extract_failed":
    "Extraction failed: the audio could not be taken from the file, or the downloaded archive could not be unpacked.",
  "error.smoke_test_failed": "The new engine failed its test run and was not installed.",
  "error.nothing_to_roll_back": "There is no previous version to return to.",
  "error.not_in_check": "That item was not part of the last update check.",
  "error.transcribe_busy":
    "A transcription, comparison or update is already running; wait for it or cancel it.",
  "error.archive_locked":
    "Another homedeck process is writing to this archive. Try again when it has finished.",
  "error.not_an_archive":
    "This folder does not hold an archive of chats, or it is one of homedeck's own folders.",
  "error.unknown_chat": "The archive has no such chat.",
  "error.telegram_settings_unreadable":
    "The Telegram settings file is damaged, so nothing was changed. Repair or delete the file and try again.",
  "error.index_unavailable":
    "The search index is not available yet. Wait for it to be built, or rebuild it on the Data slide.",
  "error.query_invalid": "The query cannot be understood.",
  "error.period_unrecognized":
    "This period is not understood. Try 7d, last week, a month such as 2026-11 or two dates.",
  "error.bad_telegram_link": "Only a link to a message on t.me can be opened.",
  "error.collector_running": "Collection is already running.",
  "error.collector_not_running": "Collection is not running. Start it on the Overview slide.",
  "error.telegram_disabled": "Collection is switched off in the settings.",
  "error.telegram_not_configured":
    "The account's api_id and api_hash are not set yet. Enter them in the sign-in form or on the Settings slide.",
  "error.telegram_credentials":
    "The operating system's credential store refused the api_hash. Sign in to the system and try again.",
  "error.telegram_settings_invalid":
    "The Telegram settings were refused as invalid, so nothing was changed.",
  "error.telegram_chatimport_running":
    "ChatImport is running. Close it before collecting into the same archive.",
  "error.knowledge_invalid": "This is not valid. Check the fields and try again.",
  "error.pack_refused":
    "This pack is refused: it is damaged, does not match its checksums, or holds something a pack must not.",
  "error.pack_exists": "A pack with this id is already there.",
  "error.no_such_pack": "There is no such pack.",
  "error.assistant_busy": "An answer is already being made. Wait for it or stop it.",
  "error.assistant_no_profile": "There is no such profile. Choose one in Models.",
  "error.assistant_bad_profile":
    "This profile cannot be used: its address must be https, or http for a server on this computer.",
  "error.assistant_too_long": "The conversation is too long for the model. Start a new one.",
  "error.assistant_timeout": "The answer took too long and was stopped.",
  "error.assistant_no_conversation": "There is no such conversation.",
  "error.assistant_key_rejected": "The provider did not accept the key. Check it in Models.",
  "error.assistant_model_not_found":
    "The provider does not know this model. Load its list in Models and choose again.",
  "error.assistant_rate_limited": "The provider is limiting requests. Try again in a little while.",
  "error.assistant_unreachable":
    "The provider cannot be reached. Check the address and the network.",
  "error.assistant_invalid": "That request was refused: something in it is not valid.",
} as const;
