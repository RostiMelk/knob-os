"""Draws `apps/*/icon.png`: simple shapes in layers of glass, like iOS 27's.

    python3 assets/app-icons/draw.py [--into FOLDER] [app ...]
    cargo run -p bake

Needs numpy and pillow. A shape is a signed distance, negative inside, in units
of 1/1024 of the icon. An app is a function in `APPS`.
"""
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont
N=1024
G=1024; U=N/G   # pixels across, and units per pixel
Y,X=((np.mgrid[0:G,0:G].astype(np.float32)+.5)*U)
hexc=lambda h: np.array([int(h[i:i+2],16) for i in (0,2,4)],np.float32)/255
# shapes
circle=lambda x,y,r: np.hypot(X-x,Y-y)-r
def box(x,y,w,h,r):
    qx,qy=np.abs(X-x)-w/2+r,np.abs(Y-y)-h/2+r
    return np.hypot(np.maximum(qx,0),np.maximum(qy,0))+np.minimum(np.maximum(qx,qy),0)-r
def line(x0,y0,x1,y1,w):
    dx,dy=x1-x0,y1-y0; t=np.clip(((X-x0)*dx+(Y-y0)*dy)/(dx*dx+dy*dy),0,1)
    return np.hypot(X-x0-t*dx,Y-y0-t*dy)-w/2
def poly(pts,r=0):
    d=np.full((G,G),1e9,np.float32); s=np.ones((G,G),np.float32)
    for i,(ax,ay) in enumerate(pts):
        bx,by=pts[i-1]; ex,ey=bx-ax,by-ay; wx,wy=X-ax,Y-ay
        t=np.clip((wx*ex+wy*ey)/(ex*ex+ey*ey),0,1); d=np.minimum(d,(wx-ex*t)**2+(wy-ey*t)**2)
        a,b,c=Y>=ay,Y<by,ex*wy>ey*wx; s=np.where((a&b&c)|(~a&~b&~c),-s,s)
    return s*np.sqrt(d)-r
union=lambda *s: np.minimum.reduce(s)
cut=lambda a,*b: np.maximum.reduce([a]+[-k for k in b])
both=lambda *s: np.maximum.reduce(s)
def soft(a,b,k):
    h=np.clip(.5+.5*(b-a)/k,0,1); return b*(1-h)+a*h-k*h*(1-h)
def wedge(x,y,r,a0,a1,round_=0):
    """Clockwise from 12 o'clock, degrees."""
    th=(np.degrees(np.arctan2(X-x,y-Y))-a0)%360; span=a1-a0; rr=np.hypot(X-x,Y-y)
    side=np.where(th<span,-np.minimum(np.radians(np.minimum(th,span-th)),1.5),np.radians(np.minimum(th-span,360-th)).clip(0,1.5))
    return np.maximum(rr-r,rr*np.sin(side))
def gear(x,y,r,teeth,wide,depth,k):
    """`wide` is a tooth at its foot; `k` softens where it grows out."""
    a=np.arctan2(Y-y,X-x); step=2*np.pi/teeth; a=(a+step/2)%step-step/2
    rr=np.hypot(X-x,Y-y); u,v=rr*np.cos(a),rr*np.sin(a); half=depth*.75; rnd=16
    qx=np.abs(u-r+half)-half+rnd; qy=np.abs(v)-wide/2+(u-r+depth)*.16+rnd
    tooth=np.hypot(np.maximum(qx,0),np.maximum(qy,0))+np.minimum(np.maximum(qx,qy),0)-rnd
    return soft(rr-(r-depth),tooth,k)
SQ=lambda inset=0: ((np.abs((X-512)/(512-inset))**5+np.abs((Y-512)/(512-inset))**5)**.2-1)*(512-inset)
# drawing
def blur(a,r):
    r=int(round(r/U))
    if r<1: return a
    shape=a.shape; a=a.reshape(G,G,-1)
    for _ in range(3):
        for _ in (0,1):
            c=np.empty((G+2*r+1,)+a.shape[1:],np.float32); c[0]=0; c[1:r+1]=a[0]; c[r+1:r+1+G]=a; c[r+1+G:]=a[-1]
            c=np.cumsum(c,0,dtype=np.float64); a=((c[2*r+1:]-c[:G])/(2*r+1)).astype(np.float32).swapaxes(0,1)
    return a.reshape(shape)
cover=lambda d: np.clip(.5-d/U,0,1)
def normal(d):
    gy,gx=np.gradient(d); m=np.hypot(gx,gy)+1e-6; return gx/m,gy/m
class Icon:
    def __init__(s,top,bottom):
        t=(Y/N)[...,None]; s.px=hexc(top)*(1-t)+hexc(bottom)*t
    def over(s,a,c): s.px=s.px*(1-a[...,None])+c*a[...,None]
    def glass(s,d,top,bottom=None,a=(.96,.78),frost=14,shade=.28,shadow='000000',drop=18,rim=.85,span=None,bend=26):
        m=cover(d); inside=np.where(m>.5); y0,y1=span or (inside[0].min()*U,inside[0].max()*U)
        t=np.clip((Y-y0)/max(1,y1-y0),0,1)
        # shadow, a little of the light's color
        if shade:
            under=np.roll(m,int(drop/U),0)
            # What runs off the bottom doesn't come back in at the top.
            if drop>0: under[:int(drop/U)]=m[:1]
            s.over(blur(under,drop*1.1)*shade,hexc(shadow))
        # what shows through: frosted, and bent near the edge
        nx,ny=normal(blur(d,2)); band=np.clip(1+d/46,0,1)**2*bend
        bx=np.clip((X+nx*band)/U,0,G-1).astype(int); by=np.clip((Y+ny*band)/U,0,G-1).astype(int)
        back=blur(s.px,frost)[by,bx]
        c=hexc(top)*(1-t[...,None])+hexc(bottom or top)*t[...,None]; al=(a[0]*(1-t)+a[1]*t)[...,None]
        body=back*(1-al)+c*al
        # light gathers softly inside the edge, and sharply on it: brightest top left, echoed opposite
        lit=np.abs(nx*.45+ny*.89)**1.3
        up=np.clip(-(nx*.35+ny*.94),0,1)
        glow=np.clip(1+d/30,0,1)**2*(.16*up)
        edge=np.clip(1-np.abs(d+3.6)/3.4,0,1)*rim*(.22+.78*lit)
        body=body+(1-body)*np.clip(glow+edge,0,1)[...,None]
        s.px=s.px*(1-m[...,None])+body*m[...,None]
        return s
    def ink(s,d,c,a=1): s.over(cover(d)*a,hexc(c)); return s
    def finish(s):
        d=SQ(); nx,ny=normal(d)
        edge=np.clip(1-np.abs(d+4.5)/4.5,0,1)*(.10+.42*np.abs(ny)**2); glow=np.clip(1+d/60,0,1)**2*.10*np.clip(-ny,0,1)
        s.px=s.px+(1-s.px)*np.clip(edge+glow,0,1)[...,None]
        im=Image.fromarray((np.clip(s.px,0,1)*255+.5).astype(np.uint8)); return im.resize((512,512),Image.LANCZOS)

def words(text,x,y,size):
    """How much of each pixel the text covers, its middle at x and y."""
    font=ImageFont.truetype(str(Path(__file__).parents[1]/'fonts/GoogleSansFlex-Title.ttf'),size)
    im=Image.new('L',(G,G)); ImageDraw.Draw(im).text((x,y),text,255,font,anchor='mm')
    return np.asarray(im,np.float32)/255

# What they share is the light from above, the glass and the shadow under it.
# The ground, the composition and how much color there is are each app's own.
def radio():
    # The tile is the tuner: a scale that runs on past both sides.
    i=Icon('fbf9f5','e6e1d8')
    for k in range(-5,6):
        x=512+k*88; long=k%3==0
        i.ink(line(x,470,x,690 if long else 590,26 if long else 20),'2b2622' if long else 'a39a8e')
    i.over(words('92',248,300,204),hexc('2b2622')); i.over(words('98',776,300,204),hexc('2b2622'))
    i.glass(line(512,-60,512,1090,40),'ff5a45','ec1c24',a=(1,1),shadow='8a0f12',shade=.35,drop=14)
    i.glass(circle(512,800,104),'ff6a52','e8161f',a=(.94,.9),shadow='8a0f12',shade=.42)
    return i
def sonos():
    # Two rooms, one sound.
    i=Icon('45a5ff','0a4fe6')
    def speaker(x,y,s,a,cone,ca,cap,cap_a):
        i.glass(box(x,y,430*s,640*s,112*s),'ffffff','ffffff',a=a,shadow='0436a0',shade=.4,frost=18)
        i.glass(circle(x,y+98*s,146*s),*cone,a=ca,shade=.22,shadow='0436a0',drop=8)
        i.glass(circle(x,y+98*s,62*s),*cap,a=cap_a,shade=.22,shadow='0436a0',drop=6)
        i.glass(circle(x,y-196*s,54*s),*cone,a=ca,shade=.18,shadow='0436a0',drop=6)
    speaker(690,424,1,(.50,.30),('ffffff','ffffff'),(.42,.28),('ffffff','ffffff'),(.5,.4))
    speaker(394,574,1.12,(.98,.86),('3f9bff','0a4fe6'),(.97,.97),('ffffff','dfe9ff'),(.98,.95))
    return i
def spotify():
    # Their own, from the App Store: its disc in our glass, its bars cut out.
    i=Icon('343438','0d0d0f')
    size=916; at=(N-size)//2
    logo=Image.open(Path(__file__).with_name('spotify.png')).convert('RGB').resize((size,size),Image.LANCZOS)
    green=np.zeros((G,G),np.float32); green[at:at+size,at:at+size]=np.asarray(logo,np.float32)[...,1]/255
    disc=circle(511.5,511.5,412*size/N); bars=cover(disc+10)*np.clip(1.25-green*1.9,0,1)
    ground=i.px.copy()
    i.glass(disc,'2fee74','0fc650',a=(1,1),shadow='000000',shade=.62,drop=26)
    # The disc is thick: its edge puts the top of each bar in the shade, and
    # catches light at the bottom.
    solid=1-bars; shade=blur(np.roll(solid,int(16/U),0),14)
    lit=np.clip(np.roll(bars,int(5/U),0)-bars,0,1)
    i.over(lit*.5,hexc('d8ffe6'))
    i.px=i.px*(1-bars[...,None])+(ground*(1-.65*shade[...,None]))*bars[...,None]
    return i
def timer():
    # The whole tile is the dial, and the time left covers part of it.
    i=Icon('ffd968','ffb01f')
    for k in range(5,12):
        a=np.radians(k*30); s=1/max(abs(np.sin(a)),abs(np.cos(a)))**.62
        i.ink(line(512+376*s*np.sin(a),512-376*s*np.cos(a),512+430*s*np.sin(a),512-430*s*np.cos(a),34),'c96a00',.75)
    i.glass(wedge(512,512,1500,0,135),'ff7a1a','f4430c',a=(.95,.9),frost=8,span=(0,1024),shadow='a33a00',shade=.42,drop=10,bend=10)
    for k in range(1,5):
        a=np.radians(k*30); s=1/max(abs(np.sin(a)),abs(np.cos(a)))**.62
        i.ink(line(512+376*s*np.sin(a),512-376*s*np.cos(a),512+430*s*np.sin(a),512-430*s*np.cos(a),34),'ffffff',.92)
    i.glass(circle(512,512,150),'ffffff','fff1dc',a=(1,.97),shadow='8f3200',shade=.45)
    i.ink(line(512,512,512,420,34),'f4530f')
    return i
def alarm():
    # First light, and the time it comes.
    i=Icon('1c1a5e','ff8a4a')
    t=np.clip(Y/N,0,1)[...,None]
    stops=[(0,'17164f'),(.42,'5b3fa8'),(.7,'ff6f7d'),(1,'ffc46b')]
    px=np.zeros_like(i.px)
    for (a,ca),(b,cb) in zip(stops,stops[1:]):
        k=np.clip((t-a)/(b-a),0,1); k=k*k*(3-2*k)
        px=np.where((t>=a)&(t<=b),hexc(ca)*(1-k)+hexc(cb)*k,px)
    i.px=px.astype(np.float32)
    i.over(blur(cover(circle(512,560,330)),120)*.55,hexc('ffd9a0'))
    i.glass(circle(512,560,300),'fffaf0','ffd58a',a=(1,.97),shadow='7a2440',shade=.45,drop=22)
    i.ink(line(512,560,512,372,48),'3a1f5c'); i.ink(line(512,560,442,682,48),'3a1f5c')
    i.glass(box(512,1000,1300,480,0),'ff9a6a','ff6a5a',a=(.55,.72),frost=22,shadow='7a2440',shade=.3,drop=-10,bend=30)
    return i
def departures():
    # A corner of a transit map, where three lines meet.
    i=Icon('fdf8ec','ece2cd')
    def track(pts,top,bottom,shadow):
        d=union(*[line(*a,*b,118) for a,b in zip(pts,pts[1:])])
        i.glass(d,top,bottom,a=(.97,.95),shadow=shadow,shade=.35,drop=14,span=(0,1024),frost=10)
    track([(-80,250),(300,250),(560,510),(560,1100)],'2f8cff','0b5fe0','0a2f70')
    track([(1100,190),(860,190),(230,820),(230,1100)],'ffb02e','f58a07','7a3d00')
    track([(-80,600),(200,600),(1100,600)],'ff5147','e3211b','7a0d0a')
    ring=circle(520,560,150)
    i.glass(ring,'ffffff','f4efe6',a=(1,1),shadow='3a2a18',shade=.5,drop=18)
    i.ink(cut(circle(520,560,104),circle(520,560,58)),'2b2622')
    return i
def lights():
    # A lamp over the table, and what it lights up.
    i=Icon('2a4a4a','0c1c20')
    beam=both(poly([(392,560),(632,560),(1060,1180),(-36,1180)],10),Y*0+1e-3*(X*0)-1)
    i.over(blur(cover(beam),46)*np.clip((1180-Y)/760,0,1)*.8,hexc('ffb454'))
    i.over(blur(cover(circle(512,600,190)),90)*.75,hexc('ffc873'))
    i.ink(line(512,-40,512,250,30),'0a1214')
    i.glass(both(circle(512,590,170),583-Y),'fffbe8','ffd66b',a=(1,1),shadow='000000',shade=0,rim=.6)
    shade=soft(cut(circle(512,588,340),box(512,1000,1400,824,0)),box(512,262,150,120,44),60)
    i.glass(shade,'fff6e2','f2c98c',a=(1,1),shadow='03090b',shade=.55,drop=22)
    return i
def podcasts():
    # One episode after another.
    i=Icon('1fc8a4','056a74')
    i.glass(box(512,300,470,360,96),'ffffff','ffffff',a=(.30,.22),shadow='013a43',shade=.25,drop=14)
    i.glass(box(512,400,600,420,110),'ffffff','ffffff',a=(.50,.38),shadow='013a43',shade=.3,drop=16)
    i.glass(box(512,600,740,520,132),'ffffff','e2f6f1',a=(1,.97),shadow='013a43',shade=.45,drop=24)
    for k,h in enumerate((90,210,320,180,260,130,70)):
        x=512+(k-3)*84; i.glass(line(x,600-h/2+24,x,600+h/2-24,48),'1fc8a4','056a74',a=(1,1),shade=0,rim=.2)
    return i
def ambiance():
    # Hills in the mist, each nearer one deeper in color.
    i=Icon('ffd9b8','c79be8')
    for x,y,r,c,a in ((300,260,230,'fff4dc',.9),(860,200,260,'ffb3a6',.8)): i.over(blur(cover(circle(x,y,r)),r*.7)*a,hexc(c))
    def hill(y,high,wide,at,top,bottom,a,shadow):
        d=y+high*np.sin((X+at)/wide*2*np.pi)-Y
        i.glass(d,top,bottom,a=a,shadow=shadow,shade=.26,drop=-12,span=(y-high,1024))
    hill(470,46,1150,80,'e59ad6','b57be0',(.75,.8),'6a2f86')
    hill(640,58,980,560,'9d86ee','6d63dc',(.78,.86),'3a2a86')
    hill(820,50,1240,200,'5d6fe6','3247b8',(.85,.95),'1c2470')
    return i
def assistant():
    # A voice, as light: where its colors overlap they add up.
    i=Icon('2b1d66','110a2c')
    for x,h,c in ((192,290,'1fd0ff'),(352,520,'4f74ff'),(512,770,'a64bff'),(672,570,'ff48b0'),(832,310,'ff9340')):
        d=line(x,512-h/2+98,x,512+h/2-98,196); m=cover(d)
        i.over(blur(m,60)*.35,hexc(c))
        t=np.clip((Y-(512-h/2))/h,0,1)[...,None]; light=hexc(c)*(1.06-.2*t)
        i.px=i.px*(1-m[...,None])+(1-(1-i.px*.72)*(1-np.minimum(light,1)*.95))*m[...,None]
        i.glass(d,c,a=(.0,.0),frost=0,bend=0,shade=0,rim=.75)
    return i
def settings():
    i=Icon('6a6b73','303137')
    ring=cut(gear(512,512,412,16,96,60,16),circle(512,512,262))
    spokes=union(*[line(512,512,512+290*np.sin(t),512-290*np.cos(t),64) for t in (0,2*np.pi/3,4*np.pi/3)])
    d=cut(soft(soft(ring,spokes,40),circle(512,512,96),40),circle(512,512,44)); m=cover(d)[...,None]
    turn=np.arctan2(X-512,512-Y); brushed=.5+.5*np.cos(2*(turn-.75))
    i.over(blur(np.roll(cover(d),int(24/U),0),22)*.55,hexc('000000'))
    metal=(.75+.23*brushed)[...,None]*np.array([.985,.99,1.0],np.float32)
    i.px=i.px*(1-m)+metal*m; i.glass(d,'ffffff',a=(0,0),frost=0,bend=0,shade=0,rim=.9)
    return i
APPS=(radio,sonos,spotify,podcasts,ambiance,timer,alarm,lights,departures,assistant,settings)

if __name__=='__main__':
    args=sys.argv[1:]; into=None
    if '--into' in args: k=args.index('--into'); into=Path(args[k+1]); del args[k:k+2]
    for app in APPS:
        name=app.__name__
        if args and name not in args: continue
        to=into/f'{name}.png' if into else Path(__file__).parents[2]/'apps'/name/'icon.png'
        app().finish().save(to,optimize=True)
