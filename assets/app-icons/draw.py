"""Draws `apps/*/icon.svg`: a few plain shapes in colored glass on a tile.

    python3 assets/app-icons/draw.py [--into FOLDER]
    cargo run -p bake

An app is a function in `APPS`. The tile is 1024 wide.

What makes these work: one object with an outline no other app has, three to
five shapes and nothing tiny, one of them light and the rest supporting it,
about a third of the tile covered, on a deep tint of the app's own color. Look
at them at 40 pixels and in gray. Where one sheet of glass covers another,
`lens` draws the part that shows through.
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
        # Rounding an inner corner fills it, so the color has to reach a bit further.
        color=f'<feMorphology in="SourceGraphic" operator="dilate" radius="{soften}"/><feComposite' if soften else '<feComposite in="SourceGraphic"'
        if filled: layer('fill',f'{color} operator="in" in2="a"/>')
        light=f'<feFlood flood-color="{rim}" flood-opacity="%s"/><feComposite operator="in" in2="a"/><feComposite operator="out" in2="%s"/>'
        f+='<feGaussianBlur in="a" stdDeviation="16" result="deep"/><feOffset in="a" dy="5" result="down"/><feOffset in="a" dy="-5" result="up"/>'
        layer('glow',light%(glow,'deep')); layer('above',light%(lit[0],'down')); layer('below',light%(lit[1],'up'))
        return s.filter(f+'<feMerge>'+''.join(f'<feMergeNode in="{l}"/>' for l in layers)+'</feMerge>')
    def sheet(s,shape,top,bottom,rim='#fff',span=(0,1024),lit=(.85,.5),glow=.22,shade=.5,line=.4,soften=0,within=None):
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

def radio():
    # A set with its aerial up.
    i=Tile('#3d1216','#170608')
    aerial,body=turned(capsule(560,300,50,440),54,560,300),box(512,604,736,468,156)
    i.sheet(aerial,'#ffffff','#b4b4be',span=(160,440))
    i.sheet(body,'#ff5347','#bd0f20','#ffc4b8',span=(370,838)); i.lens(aerial,body,'#ffb0a4','#ff7466','#fff',span=(370,440))
    i.sheet(circle(376,604,138),'#ffffff','#ffbdb4',span=(466,742),shade=.35)
    i.sheet(circle(684,604,72),'#ffffff','#ffbdb4',span=(532,676),shade=.35)
    return i
def sonos():
    # Two rooms, one sound.
    i=Tile('#2b2b31','#101013')
    back,front=box(634,430,344,520,108),box(418,574,388,588,122)
    i.sheet(back,'#6c6c75','#33333a',span=(170,690))
    i.sheet(front,'#c9c9d1','#7b7b85',span=(280,868)); i.lens(back,front,'#ffffff','#c2c2cb',span=(280,690))
    i.sheet(circle(418,662,122),'#3a3a41','#19191c',span=(540,784),shade=0,line=0,lit=(.15,.5)); i.sheet(circle(418,408,46),'#3a3a41','#19191c',span=(362,454),shade=0,line=0,lit=(.15,.5))
    return i
def spotify():
    # Their own mark: its disc in our glass, its bars cut through.
    i=Tile('#003d1c','#00200f')
    k=31; o=512-12*k
    mark=('M12 0C5.4 0 0 5.4 0 12s5.4 12 12 12 12-5.4 12-12S18.66 0 12 0zm5.521 17.34c-.24.359-.66.48-1.021.24-2.82-1.74-6.36-2.101-10.561-1.141-.418.122-.779-.179-.899-.539-.12-.421.18-.78.54-.9 4.56-1.021 8.52-.6 11.64 1.32.42.18.479.659.301 1.02z'
        'm1.44-3.3c-.301.42-.841.6-1.262.3-3.239-1.98-8.159-2.58-11.939-1.38-.479.12-1.02-.12-1.14-.6-.12-.48.12-1.021.6-1.141C9.6 9.9 15 10.561 18.72 12.84c.361.181.54.78.241 1.2z'
        'm.12-3.36C15.24 8.4 8.82 8.16 5.16 9.301c-.6.179-1.2-.181-1.38-.721-.18-.601.18-1.2.72-1.381 4.26-1.26 11.28-1.02 15.721 1.621.539.3.719 1.02.419 1.56-.299.421-1.02.599-1.559.3z')
    i.sheet(path(mark).replace('/>',f' transform="translate({o:g} {o:g}) scale({k})"/>'),'#1fe06a','#0b9c42','#b4ffd0',span=(0,24))
    return i
def podcasts():
    # One episode after another.
    i=Tile('#063a35','#021715'); r='#a8fff0'
    a,b,c=box(512,330,400,300,100),box(512,420,540,360,116),box(512,570,680,440,140)
    i.sheet(a,'#0b5a52','#083f3a',r,span=(180,480))
    i.sheet(b,'#0f8074','#0b5a52',r,span=(240,600)); i.lens(a,b,'#17a392','#118073',r,span=(240,480))
    i.sheet(c,'#2ad4bd','#0c8d80','#d8fff8',span=(350,790)); i.lens(b,c,'#5cebd6','#22b8a5','#e8fffb',span=(350,600))
    for x,h in ((-172,96),(-86,208),(0,292),(86,176),(172,96)): i.sheet(capsule(512+x,572,56,h),'#ffffff','#dcfff9',span=(420,720),shade=.18,line=0,glow=0)
    return i
def ambiance():
    # The moon going down in the sea.
    i=Tile('#26206b','#0f0b33'); r='#d6ccff'
    moon=path('M610 146A268 268 0 1 0 800 494A222 222 0 0 1 610 146Z')
    far=path('M-64 640C120 520 260 520 440 606S800 720 1088 560V1088H-64Z')
    near=path('M-64 800C160 850 300 800 470 744S860 690 1088 790V1088H-64Z')
    i.light(moon,'#ffd9a0',70,.35)
    i.sheet(moon,'#fff6dc','#ffc98a','#fff',span=(146,680),soften=14)
    i.sheet(far,'#6a5cf0','#3d2fb0',r,span=(550,1024)); i.lens(moon,far,'#c9b4ff','#9a86f8','#fff',span=(550,680))
    i.sheet(near,'#4036b8','#1c1666',r,span=(720,1024))
    return i
def timer():
    # An hourglass.
    i=Tile('#3b2008','#170b02'); r='#ffe0b0'
    glass=path('M300 214H724C724 404 556 440 556 512S724 620 724 810H300C300 620 468 584 468 512S300 404 300 214Z')
    i.sheet(glass,'#8a4d12','#5c2f08',r,span=(214,810))
    i.lens(box(512,430,600,160,0),glass,'#ffd873','#ffb23a','#fff4d6',span=(350,510))
    i.sheet(box(512,608,26,204,0),'#ffb23a','#ffb23a',shade=0,line=0,glow=0,lit=(0,0))
    i.lens(ellipse(512,860,260,200),glass,'#ffd873','#ff9417','#fff4d6',span=(660,810))
    for y in (196,828): i.sheet(capsule(512,y,540,92),'#ffffff','#ffcf98',span=(y-46,y+46),shade=.4)
    return i
def alarm():
    # A clock with two bells.
    i=Tile('#40102a','#190510')
    face=circle(512,560,292)
    bells=[turned(path('M362 300A150 150 0 0 1 662 300Z'),a,512,560) for a in (-41,41)]
    for a in (-1,1): i.sheet(turned(capsule(512,872,68,130),a*33,512,560),'#ff4f91','#c51257','#ffd0e0',span=(760,880),shade=.3)
    for b in bells: i.sheet(b,'#ff5c9a','#d0145c','#ffd0e0',span=(170,400))
    i.sheet(face,'#ffffff','#ffb6cf',span=(268,852))
    hand='#c8135a'
    i.sheet(path('M512 414V560L616 632').replace('/>',f' fill="none" stroke="{hand}" stroke-width="58" stroke-linecap="round" stroke-linejoin="round"/>'),hand,hand,shade=0,line=0,glow=0,lit=(0,0))
    return i
def lights():
    # A table lamp, lit.
    i=Tile('#3a2a08','#160f02')
    shade=rounded([(368,172),(656,172),(826,580),(198,580)],74); stem,base=capsule(512,650,60,400),capsule(512,836,372,88)
    i.light(ellipse(512,640,300,120),'#ffb52e',70,.55)
    i.sheet(stem,'#ffb52e','#b86a00','#ffe9b8',span=(560,850)); i.sheet(base,'#ffc95a','#c47a08','#fff0cc',span=(792,880))
    i.sheet(shade,'#fff7d6','#ffbe1f','#fff',span=(172,580)); i.lens(capsule(512,600,60,300),shade,'#ffffff','#fff0b4','#fff',span=(450,580))
    return i
def departures():
    # The train pulls in.
    i=Tile('#0c2350','#040d22')
    body=box(512,460,520,620,180)
    for a in (-1,1): i.sheet(path(f'M{512+a*130} 700L{512+a*190} 700L{512+a*350} 1060L{512+a*270} 1060Z'),'#6d86b8','#33456e',span=(760,1024),shade=0)
    i.sheet(body,'#5fb0ff','#0b50e0','#d4e9ff',span=(150,770),shade=.6)
    i.sheet(box(512,356,372,236,94),'#ffffff','#bcd8ff',span=(238,474),shade=.3,line=0)
    for x in (384,640): i.sheet(circle(x,634,48),'#ffffff','#d6e7ff',span=(586,682),shade=.25,line=0)
    return i
def assistant():
    # A voice, as light.
    i=Tile('#241350','#0c0620')
    bars=[capsule(x,512,190,h) for x,h in ((232,250),(372,450),(512,680),(652,500),(792,270))]
    color=(('#22d3ee','#0a93b8','#d0faff'),('#3f8cff','#1a52d8','#d0e2ff'),('#9a4dff','#5a1fd0','#e8d4ff'),('#ff45b5','#c4167e','#ffd4ee'),('#ff8a3d','#e04c12','#ffe2cc'))
    mix=(('#8ff0ff','#4cc4f4','#fff'),('#b0a8ff','#7c6cf4','#fff'),('#ff9af0','#e254cc','#fff'),('#ffb09a','#ff6a6a','#fff'))
    for k,(bar,c) in enumerate(zip(bars,color)):
        i.sheet(bar,*c,span=(170,854),shade=.35)
        if k: i.lens(bars[k-1],bar,*mix[k-1],span=(280,740))
    return i
def slip():
    # Walls all around with one way out, and an arrow that has seen it.
    i=Tile('#36104a','#14051d'); r='#f6d8ff'
    at=lambda a,d: (512+d*sin(radians(a)),528-d*cos(radians(a)))
    wall=rounded([at(a,410) for a in range(30,331,60)]+[at(a,282) for a in range(330,29,-60)],30)
    i.sheet(wall,'#dc7dff','#8a2be0',r,span=(170,890),soften=10)
    i.sheet(rounded([(512,300),(668,650),(512,574),(356,650)],44),'#ffffff','#e9bfff',span=(300,650),shade=.4,soften=10)
    return i
def settings():
    i=Tile('#3a3a42','#17171b')
    at=lambda a,r: (512+r*sin(a),512-r*cos(a))
    cog=[at(radians(t*22.5+a),r) for t in range(16) for a,r in ((-7.6,318),(-5,384),(5,384),(7.6,318))]
    d='M'+'L'.join('%.1f %.1f'%p for p in cog)+'Z'
    # Three windows, the spokes between them as wide at the rim as at the hub.
    for k in range(3):
        a,b=2*pi*k/3,2*pi*(k+1)/3; o,n=38/240,38/108
        d+='M%.1f %.1fA240 240 0 0 1 %.1f %.1fL%.1f %.1fA108 108 0 0 0 %.1f %.1fZ'%(*at(a+o,240),*at(b-o,240),*at(b-n,108),*at(a+n,108))
    i.sheet(path(d),'#ffffff','#85858e',span=(128,896),soften=12)
    i.sheet(circle(512,512,62),'#1a1a1d','#0e0e10',shade=0,line=0,lit=(.1,.6))
    return i
APPS=(radio,sonos,spotify,podcasts,ambiance,timer,alarm,lights,departures,slip,assistant,settings)

if __name__=='__main__':
    into=Path(sys.argv[2]) if sys.argv[1:2]==['--into'] else None
    for app in APPS:
        to=into/f'{app.__name__}.svg' if into else Path(__file__).parents[2]/'apps'/app.__name__/'icon.svg'
        to.write_text(app().svg())
