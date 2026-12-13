# Two rectangles picked with the Select tool, right-click on one: the menu. Then the Brush in hand, right-click on the picked shapes: the same menu.
pause 3
echo "run tools.rect" >> $FEED; pause 1
xdotool mousemove 300 200; xdotool mousedown 1; sleep 0.2; xdotool mousemove 360 250; sleep 0.2; xdotool mousemove 420 300; sleep 0.2; xdotool mouseup 1; pause 0.5
xdotool mousemove 520 250; xdotool mousedown 1; sleep 0.2; xdotool mousemove 580 300; sleep 0.2; xdotool mousemove 650 380; sleep 0.2; xdotool mouseup 1; pause 0.5
echo "run tools.select" >> $FEED; pause 1
marquee() { xdotool mousemove 260 170; xdotool mousedown 1; sleep 0.2; xdotool mousemove 500 300; sleep 0.2; xdotool mousemove 700 420; sleep 0.2; xdotool mouseup 1; pause 0.8; }
marquee
echo "run tools.brush" >> $FEED; pause 1
xdotool mousemove 580 330; pause 0.3; xdotool click 3; pause 1
shot ${NAME}-brush-menu
key Escape; pause 0.5
echo "run tools.select" >> $FEED; pause 1
marquee
xdotool mousemove 360 250; pause 0.3; xdotool click 3; pause 1
shot ${NAME}-select-menu
