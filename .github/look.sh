set -x
mkdir -p out notes/Clocks
printf '# Pendulum\n\nA note with some text.\n\n- one\n- two\n' > notes/Pendulum.md
echo '# Long' > notes/Clocks/Longcase.md
C="$HOME/Library/Application Support/rustynotes"; mkdir -p "$C"
cfg() { echo "{\"theme\":{\"active\":\"$1\"},\"recent_folders\":[\"$PWD/notes\"],\"auto_update\":false}" > "$C/config.json"; }
APP=$(ls -d target/debug/bundle/macos/*.app)
BIN="$APP/Contents/MacOS/rustynotes"
shot() { screencapture -x "out/$1.png"; }
se() { osascript -e "tell application \"System Events\" to tell process \"rustynotes\" to $1"; }
geo() { echo "$1"; se 'get {name, position, size} of windows'; se 'get {description, position, size} of buttons of window 1'; }
quit() { osascript -e 'tell application id "com.dennis.rustynotes" to quit'; sleep 3; pgrep rustynotes && pkill rustynotes; }
sw_vers
{
cfg light; open "$APP"; sleep 12; shot 1-main-light; geo first; quit
open "$APP"; sleep 6; geo relaunch; quit
cfg dark; open "$APP"; sleep 6; geo relaunch2; shot 2-main-dark
se 'keystroke "," using command down'; sleep 3; geo settings; shot 3-settings
se 'click (first button of window 1 whose subrole is "AXCloseButton")'; sleep 2; geo settings-closed
se 'set value of attribute "AXFullScreen" of window 1 to true'; sleep 4; shot 4-fullscreen; geo fullscreen
se 'set value of attribute "AXFullScreen" of window 1 to false'; sleep 4; shot 5-after-fullscreen; geo after
se 'set size of window 1 to {900, 600}'; sleep 2; shot 6-resized; geo resized
quit
"$BIN" "$PWD/notes/Pendulum.md" & sleep 6; geo file; shot 7-file
pkill rustynotes
} 2>&1 | tee out/log.txt
true
