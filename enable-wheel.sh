#!/bin/bash
set -euo pipefail
# Give the invoking desktop user read access to the mouse interface only.
mouse=$(readlink -e /dev/input/by-id/usb-1532_Razer_Viper_V3_Pro_000000000000-event-mouse)
[[ -c $mouse && $(id -u) != 0 ]]
rule=/etc/udev/rules.d/91-whale-concert-mouse.rules
printf '%s\n' 'SUBSYSTEM=="input", KERNEL=="event*", ENV{ID_SERIAL}=="1532_Razer_Viper_V3_Pro_000000000000", ENV{ID_INPUT_MOUSE}=="1", ENV{ID_INPUT_KEYBOARD}!="1", ATTRS{name}=="Razer Viper V3 Pro", SYMLINK+="input/whale-concert-mouse", RUN+="/usr/bin/setfacl -m u:'"$(id -u)"':r-- /dev/%k"' | sudo tee "$rule" >/dev/null
sudo udevadm control --reload-rules
sudo udevadm trigger --action=change --settle "/sys/class/input/${mouse##*/}"
[[ -r /dev/input/whale-concert-mouse && /dev/input/whale-concert-mouse -ef $mouse ]]
echo "Whale Concert mouse shortcut enabled."
