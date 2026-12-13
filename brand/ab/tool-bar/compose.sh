#!/bin/bash
# group name -> tools
declare -A G=( [selection]="select wandpx" [drawing]="brush" [shapes]="rect" [pixel]="pencilpx eraserpx" [tiles]="tilebrush" [text]="text" [others]="zoom transform" )
D=$1
cap() { # image caption bg fg -> captioned image
  convert -background "$3" -fill "$4" -font DejaVu-Sans -pointsize 13 label:"$2" "$1" -append "$5"
}
for theme in dark light; do
  if [ $theme = dark ]; then BG="#15131c"; FG="#cfcbe0"; else BG="#f4f1ea"; FG="#403a50"; fi
  for g in "${!G[@]}"; do
    rows=()
    morerows=()
    for t in ${G[$g]}; do
      for st in before after; do
        W=$st-$t-$theme
        convert $W-wide.png -crop 1180x46+163+46 +repage /tmp/cw.png
        convert $W-narrow.png -crop 490x46+163+46 +repage /tmp/cn.png
        convert -background "$BG" /tmp/cw.png /tmp/cn.png -splice 0x0 -gravity west -append /tmp/cwn.png
        cap /tmp/cwn.png "$(case $t in pencilpx) echo "Pencil on a pixel layer";; eraserpx) echo "Eraser on a pixel layer";; wandpx) echo "Magic wand on a pixel layer";; tilebrush) echo "Tile brush";; *) echo "$t";; esac), $st: wide window above, narrow window below" "$BG" "$FG" /tmp/r-$st-$t.png
        convert $W-narrow-more.png -crop 490x330+163+46 +repage /tmp/m-$st-$t.png
      done
      rows+=(/tmp/r-before-$t.png /tmp/r-after-$t.png)
      convert -background "$BG" /tmp/m-before-$t.png /tmp/m-after-$t.png +append -gravity north /tmp/mm-$t.png
      morerows+=(/tmp/mm-$t.png)
    done
    convert -background "$BG" "${rows[@]}" -append $D/$g-$theme-bar.png
    convert -background "$BG" "${morerows[@]}" -append $D/$g-$theme-narrow-more-open.png
  done
done
