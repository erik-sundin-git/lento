# T1-A1: Amazing Slow Downer (ASD) feature inventory

Sources: public pages only. No binaries were downloaded. Current versions: Mac 4.2.1 (macOS 10.13+, Intel and Apple Silicon) and Windows 3.7.4 (Win 7 to 11) [DL]. iOS is 7.1.x and Android is 2.9.3.

**Source keys**
- [DL] https://www.ronimusic.com/download.htm
- [W] https://www.ronimusic.com/amsldowin.htm
- [M] https://www.ronimusic.com/amsldox.htm
- [HW] https://www.ronimusic.com/download/versioninfo/asd_win_history/History.txt
- [HM] https://www.ronimusic.com/download/versioninfo/asd_mac_history/History.txt
- [SS] Official screenshots: https://www.ronimusic.com/pics/amsldowin.jpg, /pics/amsldox.png and /pics/asd_instruction.jpg (the annotated image on asd_instruction.htm)
- [RC] https://www.ronimusic.com/asd_remote_control.htm
- [FAQ] https://www.ronimusic.com/faq.htm
- [SW] https://www.ronimusic.com/software.htm
- [iOS] https://www.ronimusic.com/manuals/AudioPlayerHelp.htm
- [AND] https://www.ronimusic.com/manuals/ASD_Android_Manual.htm
- [APP] https://apps.apple.com/us/app/amazing-slow-downer/id308998718

**No public desktop manual.** The desktop help file ships only inside the app, and [RC] points to it. The desktop specs below therefore come from the product pages, both changelogs and the screenshots. Anything marked *(inferred)* is our reading of a screenshot, not a vendor statement.

## 1. Core time-stretch and pitch

| Feature | Description / values | Source | Prio |
|---|---|---|---|
| Speed change, pitch kept | Desktop range is **20% to 200%**. Mobile range is 25% to 200%. Real-time, no render step. | [W][M][iOS] | MVP |
| Logarithmic speed slider | The speed slider uses a log scale. The status bar shows speed to 0.01%, e.g. "Speed: 75.19%". | [HW 3.3.1][SS] | MVP |
| Pitch shift in semitones | Works at full or changed speed. The slider snaps to semitones. Desktop range is not published; the mobile manuals give **±12 semitones**. Plan for ±12 at minimum. | [W][HM 3.1.1][iOS][AND] | MVP |
| Fine tune in cents | 1 cent = 1/100 semitone. The status bar shows "Semitones: n" and "Cents: n" separately. | [W][SS][HW 2.5.0] | MVP |
| Numeric entry | Double-click the status bar to type speed, pitch or mix values. | [HW 3.2.0] | v1 |
| Pitch affects speed | Optional mode in which a pitch change also changes speed, like varispeed. | [HW 2.7.6] | later |
| Pitch toggle [P] | Toggles between no pitch change and the last selected pitch. | [HW 2.6.4] | v1 |
| Speed preset keys | Keys for 1/2, 1/4, 125% and 150% speed. Each toggles between that speed and 100%. | [HW 2.8.4, 3.0.0, 3.0.6] | v1 |
| Selectable engines | "Slow Down Type I to V". Type IV preserves transients (3.0.0). Type III has a higher-quality setting. Shortcut [A]. | [HM][HW][SS] | v1 (MVP needs one good engine) |
| Process bypass | Plain playback with no DSP, still looping. Has a key command. | [HW 3.0.0, 3.1.8] | MVP |
| Stereo/mono processing ("ST") | "ST" checkbox. Stereo preservation was improved over time. Mobile: mono uses less CPU and has slightly better quality. | [SS][HM 3.4.0][iOS] | MVP |

## 2. Channel, EQ and karaoke

| Feature | Description / values | Source | Prio |
|---|---|---|---|
| Mix slider (L to R) | Center = both channels. Can play left only, right only or any blend. Output always goes to both ears. Has key commands. | [SS][iOS][HW 3.2.4] | MVP |
| Volume | Logarithmic. Up/Down arrows change it. Does not affect saved files unless the "Volume control affects saving" switch is on. | [HW 2.8.0, 2.7.3, 3.1.8] | MVP |
| Graphic EQ | "EQ" checkbox. **7 vertical sliders** labelled Low / Middle / High *(inferred)*. Android documents the 7 bands as **60, 150, 400, 1k, 2.4k, 6k and 15k Hz** plus a Preamp. No dB range is published. | [SS][AND] | v1 |
| EQ presets | 10 presets: Ctrl+Shift+digit stores, Shift+digit recalls. Also a popup menu. | [HW 2.7.5, 3.1.3] | v1 |
| Karaoke / vocal removal ("KA") | Center-channel cancellation with stereo and mono modes. Toggle with Shift+K. Has karaoke presets. Reviews say results are imperfect. | [SS][HW 2.7.0, 2.7.3, 3.2.3, 3.4.0] | v1 |

## 3. Loop, position and markers

| Feature | Description / values | Source | Prio |
|---|---|---|---|
| A-B loop | Start and End sliders plus a "Loop" checkbox. Plays only the region between them. | [SS] | MVP |
| Mark buttons | "Start Pt." and "End Pt." capture the current position during playback. | [SS][HW 2.5.5] | MVP |
| Min / Sec / Frame fields | Spin boxes for exact start and end. A frame is probably a CD frame, 1/75 s *(inferred)*. Accept typed input. | [SS][HW 1.1.9] | MVP |
| Nudge loop | Ctrl + loop keys move the start or end by one frame. Ctrl + moving the start keeps the loop length. | [HW 2.0.1, 2.6.0, 1.1.8] | v1 |
| Double / halve loop | Keys B and N. Mobile also has "x2" and "1/2". | [HW 3.5.1][iOS] | v1 |
| Shift loop by its length | Mobile only, via the arrow buttons. | [iOS] | v1 |
| Wait between loops | Off, N seconds, or a wait equal to the loop length. | [HW 2.6.1] | v1 |
| Delay before playback | Mobile range is 1 to 30 s. Can be combined with the wait between loops. | [HW 3.1.8, 3.2.1][iOS] | v1 |
| Change speed/pitch at new loop | Raises speed (or pitch) by a step every N loops, for practice ramp-up, then resets. | [HW 2.8.3, 3.0.8, 3.4.9][AND] | v1 |
| Loop count | Loop N times or forever. Mobile only. | [iOS] | v1 |
| Presets (saved loops) | 10 per song (keys 0 to 9). Each stores the loop plus a comment, e.g. "Solo bar 16-32". Can import/export, auto-create, autoload, and recall loop points only. There are next/previous loop keys. Mobile allows unlimited named loops that also store speed, pitch and mix, with iCloud sync. | [SS][HM 1.0.4, 2.6.9, 2.7.9, 2.8.5, 4.1.9][iOS][AND] | MVP (loops), v1 (presets) |
| Reset song parameters | One key resets speed, pitch and the rest. | [HW 3.6.8] | v1 |
| Cue slider | Shuttle for fast forward and rewind. Left/right arrows move by seconds. | [SS][HW 1.1.1, 2.7.5] | MVP |
| Rewind on stop | Rewinds 0 to 99 s each time Stop is pressed. | [HW 2.7.4] | v1 |
| Hold / sustain | Key [H] freezes and sustains the current sound. Right arrow moves to the next chunk; left arrow goes back 1 s. Shown as "Hold: Off" in the status bar. | [HW 2.6.4][SS] | later |
| Time display | Large mm:ss:ff readout. | [SS] | MVP |
| Markers beyond A/B | No named markers. iOS users have asked for them. | [APP] | later (differentiator) |
| Waveform display | Not present on desktop. | [SS] | v1 (differentiator) |
| BPM tap | Mobile only: tap along to set the BPM label. | [iOS] | later |

## 4. Sources, formats, CD and video

| Feature | Description / values | Source | Prio |
|---|---|---|---|
| Audio files | WAV (including 32-bit float, compressed, and 192 kHz), MP3 (VBR, ID3v2.4), AIFF, AAC/M4A/MP4, ALAC, FLAC (8 to 24 bit, 96 kHz), Ogg Vorbis, Musepack, WMA (Windows), SD2, CAF, AMR, M4B, MPEG-DASH (Windows 10). Minimum length 250 ms. | [W][M][HW][HM] | MVP: WAV/MP3/FLAC/Ogg; v1: AAC/M4A/ALAC/Opus |
| DRM files | Limited mode for iTunes .m4p and WMA DRM: speed ≥25% (Mac) or ≥50% (Windows), no karaoke or mix. | [HM 3.0.5][HW 3.1.9][FAQ] | out of scope |
| Audio CD player | "CD Player / File Player" dropdown, eject button, CD-Text, freedb and track-name lookup, 10 presets per CD track. | [SS][HW 2.6.6, 2.7.8][HM 2.6.2] | later (Linux: libcdio) |
| Video files | Mac 4.x opens .mov/.m4v (audio track only). iOS imports video. | [HM 4.0.1, 4.0.6][APP] | v1 (via an FFmpeg demuxer) |
| Streaming | Apple Music and Spotify are not supported on desktop. | [W][M] | out of scope |

## 5. Playlist and track list

All entries in this section come from [HW] and [HM] (3.0.x to 3.7.x).

| Feature | Description / values | Prio |
|---|---|---|
| Track list | Drag and drop, unlimited entries, reorder, delete, sort (including random; selecting the same sort again reverses it). Shows ID3 artist and title. | MVP (simple list) |
| Playlists | Import/export .m3u, .m3u8 and .pls. Import .wpl and iTunes/WMP libraries. Recent playlists. Remembers the last playlist. | v1 (m3u), later (rest) |
| Track flow | Loop playlist, autostart next track, reset settings on track change. Ctrl/Shift+Up/Down changes track. | v1 |
| Window title | Shows the file and folder name. | MVP |

## 6. Export / save

| Feature | Description / values | Source | Prio |
|---|---|---|---|
| Save processed song | "Save song as…" with "Processed stereo" applies speed, pitch, EQ and the rest to a file. Output is 44.1 kHz, 16-bit, stereo. | [FAQ] | MVP (CLI core) |
| Output formats | Windows: WAV, MP3 (LAME, CBR and VBR), WMA, Ogg (built in), FLAC. Mac: WAV, AIFF, CAF, MP3, AAC/M4A, QuickTime movie. | [HW 2.6.5, 3.1.0, 3.6.3][HM 2.6.5, 2.7.8, 4.2.0] | MVP: WAV/FLAC; v1: MP3/Ogg/Opus |
| Save loop only | Saves the loop region, optionally as several copies (repeated). Mobile exports only the loop when Loop is on. | [HW 2.5.5][AND] | MVP |
| Batch "Save all songs as WAV" | One menu item converts the whole track list. | [HW 2.6.3] | v1 |
| Save as MP3 shortcut | Ctrl/Cmd+Shift+S. | [HW 3.4.0] | v1 |
| Mobile export and share | Android exports to Music/Amazing Slow Downer/Exported Files, with "Export And Email". iOS sends by SMS. | [AND][APP] | later |

## 7. Control: keyboard, MIDI, HID

| Feature | Description / values | Source | Prio |
|---|---|---|---|
| Programmable key commands | A dialog for customising keys. | [HW 2.7.2] | v1 (defaults in MVP) |
| Known default keys | Keypad / and * change pitch (Shift = cents). [A] cycles the engine. [H] hold. [P] pitch toggle. Shift+K karaoke. B/N double/halve. 0 to 9 recall presets. Shift+digit recalls an EQ preset, Ctrl+Shift+digit stores one. Home/End reset start/end. Up/Down change volume. Left/Right seek. Ctrl/Shift+Up/Down change track. | [HW][HM] | MVP subset |
| Global hotkeys | Work while ASD is not in front. Multimedia keys, with a "foreground only" switch. | [HW 3.0.9, 3.2.7, 3.3.2] | later (MPRIS on Linux: v1) |
| MIDI remote | Pick the input in a "MIDI Commands" dialog, learn mappings, save/load templates. Supports Bluetooth MIDI pedals (iRig BlueBoard, Korg nanoKontrol). iOS adds Set Loop Start/End commands. | [RC][HW 2.8.1, 3.2.7][APP] | v1 |
| USB HID pedals | Learn button commands (e.g. VEC Infinity IN-USB-2/3). A "Toggles" switch makes a command run only while held. | [RC][HW 3.3.5, 3.3.7] | v1 |
| Apple Remote, Irman IR | Legacy remotes. | [HM 3.3.0][HW 2.7.5] | out of scope |
| Command line | `-p` starts playback of the given file. | [HW 3.6.4] | MVP (our CLI goes much further) |

## 8. Settings and UI

All entries in this section come from [HW] and [HM].

| Feature | Description / values | Prio |
|---|---|---|
| Preferences dialog | Tabs including Controls and Miscellaneous. Reverse speed slider, always on top, zoom (UI scale), ID3 and CD-Text display. | v1 |
| Dark mode, HiDPI, multi-monitor, accessibility | VoiceOver (Mac). | v1 (HiDPI and a11y), MVP (theme follows the system) |
| Update check | Built-in check for new versions. | later |
| Lower priority while saving | Saving runs at reduced priority. | later |

## 9. Mobile-only features (for reference)

Sources: [iOS], [AND], [APP] and https://www.ronimusic.com/manuals/FileSelectionHelp.htm.

- **Slider behaviour.** Fine drag (drag farther for more precision), double-tap to reset, "Tap Anywhere", "Nudge Value", and "Limit Speed/Pitch Range".
- **Loop tools.** Trim Loops view, unlimited named loops with iCloud sync, "Forward/Rewind May Extend Loop", per-song Notes, "Play From Loop Start".
- **Settings.** "Preserve Fine Tuning", "Stop After Last Song", audio quality (battery vs quality), Mix With Other Audio, Allow Sleep.
- **Import.** Wi-Fi upload, cloud import, file sharing, Apple Music library.

**Desktop takeaways (v1):** fine-drag sliders, unlimited named loops that store speed/pitch/mix, per-song notes, loop count.
