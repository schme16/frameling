# Tile cells picked with the tile Select tool, then a right-click on them (and the Flip submenu).
pause 3
xdotool mousemove 362 261; xdotool mousedown 1; sleep 0.3; xdotool mousemove 430 290; sleep 0.2; xdotool mousemove 502 314; sleep 0.3; xdotool mouseup 1
pause 0.8
xdotool mousemove 450 290; pause 0.3; xdotool click 3
pause 1
shot ${NAME}-menu
xdotool mousemove 500 477; pause 0.3; xdotool mousemove 510 478; pause 0.8
shot ${NAME}-flip
