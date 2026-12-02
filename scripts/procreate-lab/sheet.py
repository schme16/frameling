"""One picture per brush in a list: before | after | Procreate, with the eye scores in the caption.
usage: python3 scripts/procreate-lab/sheet.py out.png <dir> before,after "Title one=name1" "Title two=name2" ...
Needs `eye-<before>_<after>.json` in <dir> from compare.py. Pictures are strokes only."""
import sys,os,json
from PIL import Image,ImageDraw
out,d,labs=sys.argv[1],sys.argv[2],sys.argv[3].split(',')
items=[a.split('=',1) for a in sys.argv[4:]]
R=json.load(open(f'{d}/eye-{"_".join(labs)}.json'))
cols=labs+['pro']; names=labs+['Procreate']
W=640; GAP=8; rows=[]
for title,n in items:
    ims=[]
    for c in cols:
        im=Image.open(f'{d}/{n}-{c}.png').convert('RGB')
        s=W/im.width; im=im.resize((W,max(1,int(im.height*s))),Image.LANCZOS if s<1 else Image.BICUBIC); ims.append(im)
    rows.append((title,n,ims))
H=sum(max(i.height for i in ims)+22 for _,_,ims in rows)
sheet=Image.new('RGB',(W*len(cols)+GAP*(len(cols)-1),H+22),(250,250,250)); dr=ImageDraw.Draw(sheet)
y=0
for k,nm in enumerate(names): dr.text((k*(W+GAP)+4,y+4),nm,fill=(0,0,0))
y=22
for title,n,ims in rows:
    sc=' -> '.join('%.2f'%R[n][l]['total'] for l in labs) if n in R else ''
    dr.text((4,y+4),f'{title}   (eye score {sc}, lower is closer)',fill=(0,0,0)); y+=22
    for k,im in enumerate(ims): sheet.paste(im,(k*(W+GAP),y))
    y+=max(i.height for i in ims)
sheet.save(out)
