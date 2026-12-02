"""Eye score: how far a stroke picture is from Procreate's, by what the eye sees. Lower is better, 0 is the same picture.
Parts (each about 0 to 1):
  mass   the density of ink blurred at four scales (where the ink sits, how big, how soft its edges are)
  grain  the strength of the detail at five sizes of speck, in the stroke only (tiny dots against big dots, smooth against speckled)
  edge   how soft the stroke's edge is across the line (the width of the fade, against the width of the body)
  ssim   structural similarity of both pictures, blurred a little and shrunk to 1/1, 1/2 and 1/4
  ink    the total ink, as a ratio
"""
import sys,os,json,math
import numpy as np
from PIL import Image

def alpha(p):
    L=np.asarray(Image.open(p).convert('L')).astype(float); return np.clip((222-L)/(222-20),0,1)

def gauss(a,s):
    if s<=0.01: return a
    h,w=a.shape; ph,pw=h+int(6*s)*2,w+int(6*s)*2
    ky=np.fft.fftfreq(ph)[:,None]; kx=np.fft.fftfreq(pw)[None,:]
    g=np.exp(-2*(math.pi**2)*s*s*(kx*kx+ky*ky))
    pad=np.pad(a,((int(6*s),)*2,(int(6*s),)*2),mode='edge')
    f=np.real(np.fft.ifft2(np.fft.fft2(pad,(ph,pw))*g))
    o=int(6*s); return f[o:o+h,o:o+w]

def shrink(a,k):
    if k==1: return a
    h,w=(a.shape[0]//k)*k,(a.shape[1]//k)*k
    return a[:h,:w].reshape(h//k,k,w//k,k).mean((1,3))

def ssim(a,b,s):
    c1,c2=0.01**2,0.03**2
    ma,mb=gauss(a,s),gauss(b,s)
    va=gauss(a*a,s)-ma*ma; vb=gauss(b*b,s)-mb*mb; cab=gauss(a*b,s)-ma*mb
    m=((2*ma*mb+c1)*(2*cab+c2))/((ma*ma+mb*mb+c1)*(va+vb+c2))
    return m

def up(A):
    if A.shape[1]>=1060: return A
    im=Image.fromarray((A*255).astype(np.uint8)).resize((1060,int(round(A.shape[0]*1060/A.shape[1]))),Image.BICUBIC)
    return np.asarray(im).astype(float)/255

def rise(A):
    # how wide the edge of the stroke is, 10 to 90 percent of the way up, against how wide the whole stroke is (middle half of the line)
    cols=np.where(A.max(0)>0.12)[0]
    if len(cols)<16: return None
    c0,c1=cols[0],cols[-1]; a=A[:,c0+(c1-c0)//4:c1-(c1-c0)//4+1]
    pr=gauss(a.mean(1,keepdims=True).repeat(3,1),1.5)[:,0]; m=pr.max()
    if m<0.05: return None
    pr=pr/m; idx=np.where(pr>0.1)[0]
    if len(idx)<4: return None
    lo,hi=idx[0],idx[-1]; core=np.where(pr>0.9)[0]
    if len(core)==0: return None
    up_=core[0]-lo; dn=hi-core[-1]
    return max(0.5,(up_+dn)/2)/max(1,hi-lo)

def solid(A):
    # how much of the stroke, across the line, is as dark as ink gets (a soft airbrush never is; a hard bar always is). Middle half of the line.
    cols=np.where(A.max(0)>0.12)[0]
    if len(cols)<16: return None
    c0,c1=cols[0],cols[-1]; a=A[:,c0+(c1-c0)//4:c1-(c1-c0)//4+1]
    pr=gauss(a.mean(1,keepdims=True).repeat(3,1),1.5)[:,0]
    seen=(pr>0.1).sum()
    return float((pr>0.9).sum())/max(1,seen) if seen>3 else None

def section(P,Q):
    # the across-the-line profile of both over the middle half of Procreate's stroke, lined up on each one's centre of ink
    cols=np.where(P.max(0)>0.12)[0]
    if len(cols)<16: return 0.3
    c0,c1=cols[0],cols[-1]; sl=slice(c0+(c1-c0)//4,c1-(c1-c0)//4+1)
    pp=gauss(P[:,sl].mean(1,keepdims=True).repeat(3,1),2)[:,0]; pq=gauss(Q[:,sl].mean(1,keepdims=True).repeat(3,1),2)[:,0]
    if pp.sum()<=0 or pq.sum()<=0: return 1.0
    ys=np.arange(len(pp)); cp=(pp*ys).sum()/pp.sum(); cq=(pq*ys).sum()/pq.sum()
    n=len(pp); sh=np.interp(ys+(cq-cp),ys,pq,left=0,right=0)  # ours moved onto theirs
    return float(math.sqrt(((pp-sh)**2).mean()/max(1e-6,(pp**2).mean())))

def parts(P,Q):
    P,Q=up(P),up(Q)
    H,W=P.shape; k=W/1060.0
    # where either has ink (a little way round it): the sums below look only there, so a thin stroke in a big empty picture counts as much as a fat one
    reg=(np.maximum(gauss(P,8*k),gauss(Q,8*k))>0.03)
    if reg.sum()<50: reg=np.ones_like(reg)
    # mass: the density of ink at four scales, as a share of how much ink Procreate's picture has
    ms=[]
    for s in (1.5,4,10,25):
        gp,gq=gauss(P,s*k),gauss(Q,s*k)
        ms.append(math.sqrt(((gp-gq)**2)[reg].mean()/max(1e-4,(gp**2)[reg].mean())))
    mass=min(1.5,float(np.mean(ms)))
    # grain: band energy inside the stroke
    gs=[]
    sig=[1.0,2.0,4.0,8.0,16.0,32.0]
    bl_p=[gauss(P,s*k) for s in sig]; bl_q=[gauss(Q,s*k) for s in sig]
    for i in range(len(sig)-1):
        ep=((bl_p[i]-bl_p[i+1])**2)[reg].mean(); eq=((bl_q[i]-bl_q[i+1])**2)[reg].mean()
        gs.append(min(3.0,abs(math.log((ep+3e-4)/(eq+3e-4)))))
    grain=float(np.mean(gs))/3.0*1.5
    # edge softness across the line, over the middle half of the stroke
    def soft(A):
        cols=np.where(A.max(0)>0.15)[0]
        if len(cols)<8: return None
        c0,c1=cols[0],cols[-1]; a=A[:,c0+(c1-c0)//4:c1-(c1-c0)//4+1]
        pr=gauss(a.mean(1,keepdims=True).repeat(3,1),2*k)[:,0]
        if pr.sum()<=0: return None
        cs=np.cumsum(pr)/pr.sum()
        q=lambda f:np.searchsorted(cs,f)
        body=max(1,q(0.75)-q(0.25)); span=max(1,q(0.95)-q(0.05))
        return span/body
    sp,sq=rise(P),rise(Q)
    edge=min(1.5,abs(math.log(sp/sq)))/1.5*1.2 if sp and sq else 0.4
    # ssim on blurred, shrunk
    ss=[]
    for kk in (1,2,4):
        a,b=shrink(gauss(P,1.2*k),kk),shrink(gauss(Q,1.2*k),kk)
        m_=ssim(a,b,max(1.5,5*k/ kk)); r_=shrink(reg.astype(float),kk)>0.5; ss.append(1-float(m_[r_].mean() if r_.sum()>10 else m_.mean()))
    ssimv=float(np.mean(ss))
    s1,s2=solid(P),solid(Q)
    solidv=abs(s1-s2) if s1 is not None and s2 is not None else 0.2
    ink=min(2.0,abs(math.log(max(Q.sum(),1e-3)/max(P.sum(),1e-3))))
    return dict(mass=mass,grain=grain,edge=edge,solid=solidv*1.2,ssim=ssimv,ink=ink*0.5,section=section(P,Q))

def total(d): return (d['mass']+d['grain']+d['edge']+2*d['solid']+0.5*d['ssim']+d['ink']+1.5*min(1.2,d['section']))/8*2

def score_dir(D,label):
    res={}
    for f in sorted(os.listdir(D)):
        if not f.endswith('-pro.png'): continue
        n=f[:-8]; q=f'{D}/{n}-{label}.png'
        if not os.path.exists(q): continue
        P=alpha(f'{D}/{f}'); Q=alpha(q)
        if P.shape!=Q.shape: continue
        d=parts(P,Q); d['total']=total(d); res[n]=d
    return res

if __name__=='__main__':
    D=sys.argv[1]; labs=sys.argv[2].split(','); show=sys.argv[3:] 
    R={l:score_dir(D,l) for l in labs}
    for l in labs:
        v=[x['total'] for x in R[l].values()]; print(l,'n=%d mean %.4f'%(len(v),np.mean(v)))
    l=labs[-1]
    order=sorted(R[l].items(),key=lambda kv:-kv[1]['total'])
    print('rank (worst first) for',l)
    for i,(n,d) in enumerate(order[:int(os.environ.get('TOP','25'))]):
        print('%3d %-34s %.3f  '%(i+1,n[:34],d['total'])+' '.join('%s %.2f'%(k,d[k]) for k in ('mass','grain','edge','solid','ssim','ink','section')))
    for n in show:
        order_i=[x[0] for x in order].index(n)+1 if n in R[l] else -1
        print('>>',n,'rank',order_i,'of',len(order),' '+' | '.join('%s %.3f'%(lb,R[lb][n]['total']) for lb in labs if n in R[lb]))
