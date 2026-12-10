RustNgo — a light browser for Windows 10 / 11
=============================================
Website: https://ardiiigamer.github.io/RustNgo/
Source code: https://github.com/Ardiiigamer/RustNgo (MIT licence)

The interface is in English, French or Chinese: RustNgo follows the Windows language
(Settings > Language to change it).

RUN
1. Extract the whole folder (right-click the .zip > "Extract All") to your disk.
   RustNgo.exe, rustngo-mcp.exe, rustngo-traducteur.exe, onnxruntime.dll and WebView2Loader.dll
   must stay side by side.
2. Double-click RustNgo.exe.
3. On first launch, Windows may show "Windows protected your PC" (the program isn't signed).
   Click "More info", then "Run anyway".

If a message mentions "WebView2 Runtime": install it (free, from Microsoft) from
https://go.microsoft.com/fwlink/p/?LinkId=2124703 — most PCs already have it.

UPDATE
Replace the files in this folder with the new version's (with RustNgo closed).
You can also drop the new RustNgo.exe here as RustNgo.new.exe: RustNgo then offers to restart
and reopens your tabs on the new version.
Your settings, bookmarks and history are kept (they're stored elsewhere, see below).
What's new: Settings > "See what's new".

SHORTCUTS
Ctrl+T new tab · Ctrl+W close · Ctrl+Shift+T reopen closed tab
Ctrl+Shift+N switch the tab to private browsing (and back)
Ctrl+L or F6 address bar (arrows to pick a suggestion) · Ctrl+Shift+A search tabs
Ctrl+Tab next tab · Ctrl+1…9 go to tab
Ctrl+D bookmark · Ctrl+Shift+O bookmarks and Chrome import
Ctrl+H history · Ctrl+J downloads · Ctrl+F find
F11 full screen (Esc to leave) · F12 developer tools

SITE SECURITY
The padlock turns orange (weak points) or red (serious flaw) based on what the site shows.
Click it for details. The check is passive: nothing is sent to the site.
It can be turned off in Settings.

TRANSLATION (scans, subtitles, pages)
The 文A button in the toolbar. Text is translated into the interface language. By default it's
sent to Google (without cookies or account). The offline PC translator (Settings > Translation
service) keeps everything on the computer, into English, French or Chinese; its models are
downloaded once.

WHERE IS MY DATA?
Settings, history, bookmarks, downloads: %APPDATA%\RustNgo
Cache and filter lists: %LOCALAPPDATA%\RustNgo
If something goes wrong, a log is written to %LOCALAPPDATA%\RustNgo\debug.log

UNINSTALL
Delete the RustNgo folder and the two folders above.
