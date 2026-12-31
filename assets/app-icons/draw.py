"""Draws `apps/*/icon.svg`: a few plain shapes in colored glass on a tile.

    python3 assets/app-icons/draw.py [--into FOLDER]
    cargo run -p bake

An app is a function in `APPS`. The tile is 1024 wide. What one sheet of glass
does to another where they cross is the picture, so `lens` draws that part.
"""
import sys
from math import cos, hypot, pi, radians, sin
from pathlib import Path

# shapes
circle=lambda x,y,r: f'<circle cx="{x}" cy="{y}" r="{r}"/>'
ellipse=lambda x,y,a,b: f'<ellipse cx="{x}" cy="{y}" rx="{a}" ry="{b}"/>'
box=lambda x,y,w,h,r: f'<rect x="{x-w/2:g}" y="{y-h/2:g}" width="{w}" height="{h}" rx="{r:g}"/>'
capsule=lambda x,y,w,h: box(x,y,w,h,min(w,h)/2)
path=lambda d: f'<path fill-rule="evenodd" clip-rule="evenodd" d="{d}"/>'
turned=lambda shape,a,x=512,y=512: shape.replace('/>',f' transform="rotate({a} {x} {y})"/>')
def sector(x,y,r,a):
    """Clockwise from 12 o'clock, degrees."""
    t=radians(a); return path(f'M{x} {y}V{y-r}A{r} {r} 0 {int(a>180)} 1 {x+r*sin(t):.1f} {y-r*cos(t):.1f}Z')
def rounded(pts,r):
    """A polygon, each corner a curve that starts `r` before it."""
    d=''
    for i,(x,y) in enumerate(pts):
        ends=[]
        for px,py in (pts[i-1],pts[(i+1)%len(pts)]):
            k=r/hypot(px-x,py-y); ends.append(f'{x+(px-x)*k:.1f} {y+(py-y)*k:.1f}')
        d+=f'{"L" if d else "M"}{ends[0]}Q{x:.1f} {y:.1f} {ends[1]}'
    return path(d+'Z')
def squircle():
    """What the knob cuts the tile to."""
    at=lambda t: (abs(cos(t))**5+abs(sin(t))**5)**-.2*512
    return path('M'+'L'.join(f'{512+cos(t)*at(t):.1f} {512+sin(t)*at(t):.1f}' for t in (2*pi*k/200 for k in range(200)))+'Z')

class Tile:
    def __init__(s,top,bottom):
        s.defs=[]; s.body=[f'<rect width="1024" height="1024" fill="{s.fade(top,bottom,(0,1024))}"/>']
    def define(s,tag,attrs,inside):
        n=f'{tag[0]}{len(s.defs)}'; s.defs.append(f'<{tag} id="{n}" {attrs}>{inside}</{tag}>'); return f'url(#{n})'
    def fade(s,top,bottom,span):
        return s.define('linearGradient',f'gradientUnits="userSpaceOnUse" x1="0" x2="0" y1="{span[0]}" y2="{span[1]}"',f'<stop stop-color="{top}"/><stop offset="1" stop-color="{bottom}"/>')
    def filter(s,steps):
        return s.define('filter','filterUnits="userSpaceOnUse" x="-64" y="-64" width="1152" height="1152" color-interpolation-filters="sRGB"',steps)
    def finish(s,rim,lit,glow,shade=0,line=0,soften=0,filled=True):
        """How glass catches light: its upper and lower edges shine, a dark line runs around it."""
        k=soften*1.6; layers=[]
        f=(f'<feGaussianBlur in="SourceAlpha" stdDeviation="{soften}"/><feComponentTransfer result="a"><feFuncA type="linear" slope="{k:g}" intercept="{(1-k)/2:g}"/></feComponentTransfer>'
            if soften else '<feOffset in="SourceAlpha" result="a"/>')
        def layer(name,steps):
            nonlocal f
            f+=steps[:-2]+f' result="{name}"/>'; layers.append(name)
        if shade: layer('shadow',f'<feFlood flood-opacity="{shade}"/><feComposite operator="in" in2="a"/><feOffset dy="22"/><feGaussianBlur stdDeviation="22"/>')
        if line: layer('line',f'<feMorphology in="a" operator="dilate" radius="3" result="wide"/><feFlood flood-opacity="{line}"/><feComposite operator="in" in2="wide"/>')
        if filled: layer('fill','<feComposite in="SourceGraphic" operator="in" in2="a"/>')
        light=f'<feFlood flood-color="{rim}" flood-opacity="%s"/><feComposite operator="in" in2="a"/><feComposite operator="out" in2="%s"/>'
        f+='<feGaussianBlur in="a" stdDeviation="16" result="deep"/><feOffset in="a" dy="5" result="down"/><feOffset in="a" dy="-5" result="up"/>'
        layer('glow',light%(glow,'deep')); layer('above',light%(lit[0],'down')); layer('below',light%(lit[1],'up'))
        return s.filter(f+'<feMerge>'+''.join(f'<feMergeNode in="{l}"/>' for l in layers)+'</feMerge>')
    def sheet(s,shape,top,bottom,rim='#fff',span=(0,1024),lit=(.85,.5),glow=.22,shade=.5,line=.9,soften=0,within=None):
        if within: shape=f'<g clip-path="{s.define("clipPath","",within)}">{shape}</g>'
        s.body.append(f'<g filter="{s.finish(rim,lit,glow,shade,line,soften)}" fill="{s.fade(top,bottom,span)}">{shape}</g>')
    def lens(s,back,front,top,bottom,rim='#fff',span=(0,1024),lit=(.75,.4)):
        """The part of `back` seen through `front`, its corners rounded by the glass."""
        s.sheet(back,top,bottom,rim,span,lit,shade=0,line=0,soften=12,within=front)
    def light(s,shape,color,soft,strength):
        s.body.append(f'<g filter="{s.filter(f"""<feGaussianBlur stdDeviation="{soft}"/>""")}" fill="{color}" opacity="{strength}">{shape}</g>')
    def svg(s):
        s.body.append(f'<g filter="{s.finish("#fff",(.5,.3),.2,filled=False)}">{squircle()}</g>')
        return '\n'.join(['<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024">','<defs>',*s.defs,'</defs>',*s.body,'</svg>',''])

# A little red and blue on top of gray: icons that move or fade lose that much
# to the screen's 16-bit color, and would look green without it.
INK=('#1f1d22','#0b0a0d')
def radio():
    # A set with its aerial up.
    i=Tile(*INK); r='#ff9a86'
    aerial,body=turned(capsule(560,300,48,520),52,560,300),box(512,606,808,548,148)
    i.sheet(aerial,'#d6d6dc','#85858d',span=(120,480)); i.sheet(circle(764,142,52),'#ffffff','#b9b9c2',span=(90,194),shade=.3)
    i.sheet(body,'#cf1d22','#7c0c13',r); i.lens(aerial,body,'#ff7a68','#e8403c','#ffd0c4',span=(332,480))
    i.sheet(circle(356,606,190),'#ffffff','#ffb9ac',span=(416,796),shade=.4)
    i.sheet(circle(356,606,78),'#7a0c12','#4a060a',r,shade=0,line=0)
    i.sheet(capsule(736,500,212,48),'#ffffff','#ffcabf',span=(476,524),shade=.3,line=.4)
    i.sheet(circle(736,672,84),'#ffffff','#ffb9ac',span=(588,756),shade=.4,line=.6)
    return i
def sonos():
    # Two rooms, one sound.
    i=Tile('#0b2a66','#04123a'); r='#8fc0ff'
    back,front=box(654,430,372,576,112),box(396,580,412,640,124)
    i.sheet(back,'#1b57c4','#0d357f',r)
    i.sheet(front,'#1a4db0','#0b2c70',r); i.lens(back,front,'#4b9dff','#2566d8','#cfe4ff')
    i.sheet(circle(396,676,140),'#ffffff','#8fbcff','#fff',span=(530,820)); i.sheet(circle(396,676,56),'#12367c','#0a2050',r,shade=0,line=0); i.sheet(circle(396,390,50),'#ffffff','#a9ccff','#fff',span=(340,440))
    return i
def spotify():
    # Their own mark: its disc in our glass, its bars cut through.
    i=Tile('#003d1c','#00200f')
    k=33.4; o=512-12*k
    mark=('M12 0C5.4 0 0 5.4 0 12s5.4 12 12 12 12-5.4 12-12S18.66 0 12 0zm5.521 17.34c-.24.359-.66.48-1.021.24-2.82-1.74-6.36-2.101-10.561-1.141-.418.122-.779-.179-.899-.539-.12-.421.18-.78.54-.9 4.56-1.021 8.52-.6 11.64 1.32.42.18.479.659.301 1.02z'
        'm1.44-3.3c-.301.42-.841.6-1.262.3-3.239-1.98-8.159-2.58-11.939-1.38-.479.12-1.02-.12-1.14-.6-.12-.48.12-1.021.6-1.141C9.6 9.9 15 10.561 18.72 12.84c.361.181.54.78.241 1.2z'
        'm.12-3.36C15.24 8.4 8.82 8.16 5.16 9.301c-.6.179-1.2-.181-1.38-.721-.18-.601.18-1.2.72-1.381 4.26-1.26 11.28-1.02 15.721 1.621.539.3.719 1.02.419 1.56-.299.421-1.02.599-1.559.3z')
    i.sheet(path(mark).replace('/>',f' transform="translate({o:g} {o:g}) scale({k})"/>'),'#1fe06a','#0b9c42','#b4ffd0',span=(0,24))
    return i
def podcasts():
    # One episode after another.
    i=Tile(*INK); r='#9ffbe6'
    a,b,c=box(512,330,440,360,104),box(512,430,590,420,118),box(512,580,740,470,132)
    i.sheet(a,'#0c3f3a','#072926',r)
    i.sheet(b,'#0c5a52','#083c38',r); i.lens(a,b,'#17867a','#0f655d',r)
    i.sheet(c,'#0d6f65','#07453f',r); i.lens(b,c,'#1fb8a4','#118678',r)
    for x,h in ((-168,110),(-84,220),(0,300),(84,180),(168,90)): i.sheet(capsule(512+x,590,48,h),'#ffffff','#a8f5e4','#fff',span=(440,740),shade=.3,line=.35)
    return i
def ambiance():
    # The sun going down behind the hills.
    i=Tile('#2c1754','#150b2e'); r='#ffc9e6'
    sun,far,near=circle(610,430,232),ellipse(250,1010,640,460),ellipse(860,1130,700,440)
    i.light(sun,'#ff6a4a',90,.45)
    i.sheet(sun,'#ffc46a','#ff5f5a','#fff0d0',span=(198,662))
    i.sheet(far,'#7a2fb4','#3a1670','#e4b0ff',span=(550,1024)); i.lens(sun,far,'#ff9ab4','#f060b0','#ffe0ea',span=(560,670))
    i.sheet(near,'#3f36c0','#1d1866','#b4b4ff',span=(690,1024)); i.lens(far,near,'#8a5cf4','#4a34b8','#d8ccff',span=(690,1024))
    return i
def timer():
    # A stopwatch, the time left covering part of its face.
    i=Tile(*INK); r='#ffd59a'
    crown,face,left=box(512,186,176,220,56),circle(512,574,350),sector(512,574,268,240)
    i.sheet(crown,'#ff8a1a','#c44a06','#ffe2b0',span=(76,296))
    i.sheet(turned(box(512,170,104,110,34),40,512,574),'#ff8a1a','#c44a06','#ffe2b0',span=(200,330))
    i.sheet(face,'#4a2c0a','#241403',r); i.lens(crown,face,'#ffb85a','#f07a1c','#fff0d0',span=(224,296))
    i.sheet(left,'#ffb02e','#f2550a','#ffe9c4',span=(306,842),shade=.35)
    i.sheet(turned(capsule(512,470,44,252),240,512,574),'#ffffff','#ffe0b8',shade=.4,line=.4); i.sheet(circle(512,574,48),'#ffffff','#ffe0b8',shade=0,line=0)
    return i
def alarm():
    # Two bells, seen through the face.
    i=Tile(*INK); r='#ff9cc4'
    face=circle(512,572,340); bells=[circle(x,304,176) for x in (276,748)]
    for b in bells: i.sheet(b,'#ff2d78','#b30d4a','#ffc0d6',span=(128,480))
    i.sheet(face,'#5a1236','#30081c',r)
    for b in bells: i.lens(b,face,'#ff5f9c','#d11f64','#ffd0e2',span=(230,480))
    for hand in (capsule(512,480,60,244),turned(capsule(512,496,60,212),124,512,572)): i.sheet(hand,'#ffffff','#ffc6dc','#fff',span=(360,720),shade=.3,line=0,glow=0)
    return i
def lights():
    # A bulb, its light reaching down into the cap.
    i=Tile(*INK); r='#ffe6a0'
    glass,neck,foot=circle(512,418,300),box(512,730,268,250,70),capsule(512,866,190,92)
    i.light(glass,'#ffa41a',80,.4)
    i.sheet(foot,'#5c5c62','#2e2e32')
    i.sheet(neck,'#77777e','#3c3c42'); i.lens(foot,neck,'#a4a4ac','#77777e')
    i.sheet(glass,'#ffcf3a','#f59a00',r,span=(118,718),shade=0); i.lens(neck,glass,'#fff6d0','#ffe08a','#fff',span=(600,718))
    return i
def departures():
    # The train pulls in.
    i=Tile('#fffdf4','#f1ebda')
    body=box(512,460,564,700,190); nose=ellipse(512,860,470,250)
    for a in (-1,1): i.sheet(turned(capsule(512+a*150,900,52,330),-a*28,512+a*150,800),'#8a8794','#5d5a68',shade=0,line=0)
    i.sheet(body,'#2b8dff','#0a4fd4','#a8d4ff',shade=.28,line=0); i.lens(nose,body,'#59b4ff','#1c74f0','#d6ecff',span=(610,810))
    i.sheet(capsule(512,190,236,56),'#ffd24a','#ffb114','#fff3c4',span=(162,218),shade=.2,line=0)
    i.sheet(box(512,390,424,268,84),'#17305e','#0a1a3a','#9cc4ff',span=(256,524),shade=.2,line=0)
    for x in (346,678): i.sheet(circle(x,694,54),'#ffffff','#fff0b8',span=(640,748),shade=.25,line=0)
    return i
def assistant():
    # A voice, as light.
    i=Tile(*INK)
    bars=[capsule(x,512,212,h) for x,h in ((198,280),(355,500),(512,760),(669,560),(826,300))]
    color=(('#0fa3b8','#08707f','#a0f4ff'),('#1a62d8','#0d3f98','#a8ccff'),('#6a22cc','#421088','#d8b8ff'),('#c41a86','#820c56','#ffb0e0'),('#e0521a','#98300a','#ffd0b0'))
    mix=(('#28c8ff','#1592dc','#d8f6ff'),('#7a70ff','#4c3fe0','#dcd8ff'),('#ee44e8','#b01cb4','#ffd4fc'),('#ff5f7c','#e02c52','#ffd8dc'))
    for k,(bar,c) in enumerate(zip(bars,color)):
        i.sheet(bar,*c)
        if k: i.lens(bars[k-1],bar,*mix[k-1])
    return i
def settings():
    i=Tile(*INK)
    at=lambda a,r: (512+r*sin(a),512-r*cos(a))
    cog=[at(radians(t*22.5+a),r) for t in range(16) for a,r in ((-7.4,338),(-4.8,408),(4.8,408),(7.4,338))]
    d='M'+'L'.join('%.1f %.1f'%p for p in cog)+'Z'
    # Three windows, the spokes between them as wide at the rim as at the hub.
    for k in range(3):
        a,b=2*pi*k/3,2*pi*(k+1)/3; o,n=40/258,40/112
        d+='M%.1f %.1fA258 258 0 0 1 %.1f %.1fL%.1f %.1fA112 112 0 0 0 %.1f %.1fZ'%(*at(a+o,258),*at(b-o,258),*at(b-n,112),*at(a+n,112))
    i.sheet(path(d),'#e4e4e8','#4c4c52',span=(104,920),soften=12)
    i.sheet(circle(512,512,62),'#1a1a1d','#0e0e10',shade=0,line=0,lit=(.1,.6))
    return i
APPS=(radio,sonos,spotify,podcasts,ambiance,timer,alarm,lights,departures,assistant,settings)

if __name__=='__main__':
    into=Path(sys.argv[2]) if sys.argv[1:2]==['--into'] else None
    for app in APPS:
        to=into/f'{app.__name__}.svg' if into else Path(__file__).parents[2]/'apps'/app.__name__/'icon.svg'
        to.write_text(app().svg())
