"""Scores every brush's stroke picture against Procreate's own, for each label, with the eye measure (`eye.py`), and lists what moved.
usage: python3 scripts/procreate-lab/compare.py <dir of name-pro.png and name-<label>.png> before,after
The pictures come from `native/crates/fl-import/examples/procreate_lab.rs` (see docs/brush-import.md, "The eye measure")."""
import sys,os,json
from multiprocessing import Pool
import numpy as np
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
import eye
D=sys.argv[1]; labs=sys.argv[2].split(',')
def one(n):
    P=eye.alpha(f'{D}/{n}-pro.png'); out={}
    for l in labs:
        Q=eye.alpha(f'{D}/{n}-{l}.png')
        if Q.shape!=P.shape: continue
        d=eye.parts(P,Q); d['total']=eye.total(d); out[l]={k:float(v) for k,v in d.items()}
    return n,out
if __name__=='__main__':
    names=sorted(f[:-8] for f in os.listdir(D) if f.endswith('-pro.png'))
    with Pool(8) as p: R=dict(p.map(one,names))
    json.dump(R,open(f'{D}/eye-{"_".join(labs)}.json','w'))
    for l in labs: print(l,'mean %.4f'%np.mean([R[n][l]['total'] for n in R if l in R[n]]))
    a,b=labs[0],labs[-1]
    mv=sorted(((R[n][b]['total']-R[n][a]['total'],n) for n in R if a in R[n] and b in R[n]))
    print('best moves'); [print('  %-36s %+.3f  (%.3f -> %.3f)'%(n,d,R[n][a]['total'],R[n][b]['total'])) for d,n in mv[:12]]
    print('worst moves'); [print('  %-36s %+.3f  (%.3f -> %.3f)'%(n,d,R[n][a]['total'],R[n][b]['total'])) for d,n in mv[-12:]]
