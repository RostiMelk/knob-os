"""Draws `apps/*/icon.svg`, as the install page shows them.

    python3 assets/app-icons/draw.py [--into FOLDER]
    cargo run -p bake

An app is a function in `APPS`. The picture is 1024 wide, and a disc at most:
there's nothing behind it but light from below, which fades out before the edge.

On a knob some apps draw their own in `App::live`, as things are right now: the
time left, the next tram, how bright the lamps are. Timer, Alarm, Lights and
Departures always do, so these are examples of that with the same parts as
`stage::live`. The ones that play only do while they play: a cover then, with the
app's badge from `BADGES` in the corner. Otherwise a knob shows what's here.

What makes these work: one large thing, a ring only if there's an amount, and
the light in the color that only that app has. Look at them at 40 pixels.
"""
import re
import sys
from math import cos, radians, sin, tau
from pathlib import Path

WHITE='#ffffff'
BLACK='#000000'

APPS_AT=Path(__file__).parents[2]/'apps'
# What lights them from below.
LIGHT={
    'radio':'#ff2d55',
    'sonos':'#8a97ad',
    'spotify':'#15a548',
    'podcasts':'#16a07c',
    'ambiance':'#125f6e',
    'timer':'#e07000',
    'alarm':'#3f9bff',
    'lights':'#ffc24d',
    'bulb':'#ffc24d',
    'bulb-off':'#4a4232',
    'departures':'#1c62d8',
    'coffee':'#a8622c',
    'slip':'#5a3ce0',
    'assistant':'#e0442c',
    'settings':'#8a90a0',
}

# Angles are clockwise from the top.
at=lambda a,r: (512+r*sin(radians(a)),512-r*cos(radians(a)))
place=lambda a,r: '%.1f %.1f'%at(a,r)
n=lambda v: f'{v:.1f}'.removesuffix('.0')
circle=lambda x,y,r,color,alpha=1: f'<circle cx="{n(x)}" cy="{n(y)}" r="{n(r)}" fill="{color}"'+(f' fill-opacity="{alpha}"' if alpha<1 else '')+'/>'
ellipse=lambda x,y,w,h,color: f'<ellipse cx="{n(x)}" cy="{n(y)}" rx="{n(w)}" ry="{n(h)}" fill="{color}"/>'
box=lambda x,y,w,h,r,color: f'<rect x="{n(x-w/2)}" y="{n(y-h/2)}" width="{w}" height="{h}" rx="{r}" fill="{color}"/>'
path=lambda d,color: f'<path fill-rule="evenodd" d="{d}" fill="{color}"/>'
def line(d,wide,color,alpha=1):
    seen=f' stroke-opacity="{alpha}"' if alpha<1 else ''
    return f'<path d="{d}" fill="none" stroke="{color}" stroke-width="{wide}" stroke-linecap="round" stroke-linejoin="round"{seen}/>'
def circled(r,wide,color,alpha=1,x=512,y=512):
    return f'<circle cx="{x}" cy="{y}" r="{r}" fill="none" stroke="{color}" stroke-width="{wide}" stroke-opacity="{alpha}"/>'
def spoke(a,near,far,wide,color,alpha=1):
    return line(f'M{place(a,near)}L{place(a,far)}',wide,color,alpha)
def rounded(pts,r):
    """A polygon, each corner a curve that starts `r` before it."""
    d=''
    for i,(x,y) in enumerate(pts):
        ends=[]
        for px,py in (pts[i-1],pts[(i+1)%len(pts)]):
            k=r/((px-x)**2+(py-y)**2)**.5; ends.append(f'{x+(px-x)*k:.1f} {y+(py-y)*k:.1f}')
        d+=f'{"L" if d else "M"}{ends[0]}Q{x:.1f} {y:.1f} {ends[1]}'
    return d+'Z'

# From the fonts in `assets/fonts`, 1000 to the em: how wide, and the outline.
GLYPHS={
    '0':(626,'M312 14Q186 14 110 -90Q34 -194 34 -359Q34 -524 110 -627Q186 -730 312 -730Q438 -730 514 -626Q591 -524 591 -359Q591 -194 514 -90Q438 14 312 14ZM312 -113Q380 -113 418 -177Q456 -242 456 -358Q456 -476 418 -539Q380 -603 312 -603Q246 -603 208 -539Q170 -474 170 -358Q170 -242 207 -178Q245 -113 312 -113Z'),
    '1':(401,'M260 8Q232 8 213 -12Q194 -32 194 -60V-546L108 -484Q88 -470 66 -474Q42 -478 30 -498Q16 -516 20 -540Q24 -563 43 -576L228 -709Q235 -714 245 -718Q254 -722 268 -722Q294 -722 310 -704Q327 -686 327 -658V-60Q327 -32 307 -12Q288 8 260 8Z'),
    '4':(584,'M408 7Q382 7 363 -12Q344 -31 344 -57V-197L348 -221V-601L405 -550H346L156 -253H396L427 -254H502Q526 -254 543 -238Q560 -220 560 -197Q560 -174 543 -157Q526 -140 502 -140H92Q62 -140 41 -159Q20 -178 20 -207Q20 -218 23 -228Q26 -238 34 -250L314 -684Q324 -702 344 -713Q364 -724 386 -724Q423 -724 447 -699Q471 -674 471 -638V-57Q471 -30 452 -12Q434 7 408 7Z'),
    '5':(570,'M284 14Q220 14 173 -6Q126 -26 94 -60Q64 -92 50 -129Q38 -156 48 -181Q58 -206 82 -216Q104 -225 126 -218Q147 -211 158 -190Q167 -168 182 -148Q198 -130 222 -118Q246 -106 282 -106Q330 -106 366 -140Q401 -175 401 -230Q401 -286 367 -319Q333 -352 281 -352Q251 -352 232 -344Q212 -336 197 -319Q181 -304 158 -302Q135 -300 112 -310Q89 -320 76 -342Q63 -366 67 -396L96 -639Q100 -672 125 -694Q150 -716 183 -716H440Q464 -716 482 -698Q500 -681 500 -656Q500 -632 482 -614Q464 -597 440 -597H202L180 -418L182 -418Q205 -436 238 -447Q270 -458 315 -458Q412 -458 473 -394Q535 -330 535 -231Q535 -124 464 -55Q392 14 284 14Z'),
    '6':(570,'M288 13Q176 13 104 -55Q32 -124 32 -230Q32 -286 55 -341Q78 -396 132 -468L296 -690Q313 -712 339 -717Q365 -722 387 -706Q410 -691 414 -664Q418 -638 400 -616L277 -453L278 -452Q288 -457 304 -460Q320 -463 337 -463Q424 -463 484 -400Q544 -337 544 -238Q544 -129 471 -58Q398 13 288 13ZM288 -106Q342 -106 379 -141Q415 -176 415 -232Q415 -288 379 -323Q344 -358 289 -358Q232 -358 197 -323Q162 -288 162 -232Q162 -177 198 -141Q236 -106 288 -106Z'),
    '7':(498,'M105 -3Q81 -16 73 -42Q64 -68 78 -94L337 -594L336 -596H72Q48 -596 30 -614Q12 -632 12 -656Q12 -680 30 -698Q48 -716 72 -716H400Q438 -716 462 -692Q487 -668 487 -634Q487 -621 484 -612Q481 -602 476 -594L196 -34Q183 -8 156 0Q130 9 105 -3Z'),
    '%':(836,'M195 -380Q120 -380 68 -430Q18 -481 17 -554Q17 -628 68 -679Q120 -729 195 -729Q270 -729 322 -679Q374 -628 374 -554Q374 -481 322 -430Q271 -380 195 -380ZM195 -469Q232 -469 256 -494Q280 -518 280 -554Q280 -592 256 -616Q232 -640 195 -640Q160 -640 135 -616Q110 -592 110 -554Q110 -520 135 -494Q159 -469 195 -469ZM176 -2Q160 -12 157 -31Q154 -49 164 -64L598 -704Q609 -718 627 -722Q646 -726 660 -716Q675 -705 678 -687Q682 -668 672 -654L237 -14Q227 1 209 4Q190 8 176 -2ZM640 14Q564 14 514 -37Q462 -88 462 -161Q462 -235 513 -285Q564 -336 640 -336Q716 -336 767 -285Q818 -235 818 -161Q818 -88 767 -37Q716 14 640 14ZM640 -76Q677 -76 701 -100Q725 -124 725 -161Q725 -198 701 -223Q676 -247 640 -247Q604 -247 580 -222Q556 -198 556 -161Q556 -126 580 -101Q604 -76 640 -76Z'),
}
def words(text,x,y,size,color):
    k=size/1000; x-=sum(GLYPHS[c][0] for c in text)*k/2; out=''
    for c in text:
        out+=f'<path fill="{color}" transform="translate({x:.1f} {y}) scale({k:g})" d="{GLYPHS[c][1]}"/>'; x+=GLYPHS[c][0]*k
    return out

class Icon:
    """Lit from below. Whatever's added later is on top."""
    def __init__(self,app):
        self.defs=self.lit=self.body=''; self.count=0
        self.shine(LIGHT[app],512,819,635,.85)
    def add(self,*parts): self.body+=''.join(parts)
    def define(self,tag,inside,**how):
        self.count+=1; i='abcdefghijklmnopqrstuvwxyz'[self.count-1]
        self.defs+=f'<{tag} id="{i}" '+' '.join(f'{k.replace("_","-")}="{v}"' for k,v in how.items())+f'>{inside}</{tag}>'
        return f'url(#{i})'
    def fade(self,colors,start=(0,80),end=(0,944)):
        seen=lambda c: int((c+'ff')[7:9],16)/255
        stops=''.join(f'<stop offset="{i/(len(colors)-1):g}" stop-color="{c[:7]}" stop-opacity="{seen(c):.3g}"/>' for i,c in enumerate(colors))
        return self.define('linearGradient',stops,gradientUnits='userSpaceOnUse',x1=n(start[0]),y1=n(start[1]),x2=n(end[0]),y2=n(end[1]))
    def glow(self,stops,x,y,r):
        """`stops` are how far out, the color there, and how much of it."""
        inside=''.join(f'<stop offset="{o}" stop-color="{c}" stop-opacity="{a:g}"/>' for o,c,a in stops)
        return self.define('radialGradient',inside,gradientUnits='userSpaceOnUse',cx=x,cy=y,r=r)
    def shine(self,color,x,y,r,a):
        self.lit+=f'<rect width="1024" height="1024" fill="{self.glow([(0,color,a),(.35,color,a*.62),(.7,color,a*.16),(1,color,0)],x,y,r)}"/>'
    def lift(self,*parts,down=8,blur=14,dark=.4,color='#000'):
        """With a soft shadow, or a light of some `color`."""
        inside=f'<feDropShadow dx="0" dy="{down}" stdDeviation="{blur}" flood-color="{color}" flood-opacity="{dark}"/>'
        soft=self.define('filter',inside,filterUnits='userSpaceOnUse',x=-64,y=-64,width=1152,height=1152,color_interpolation_filters='sRGB')
        self.add(f'<g filter="{soft}">',*parts,'</g>')
    def svg(self):
        """The light goes first, with a fine grain and no edge."""
        whole=dict(x=0,y=0,width=1024,height=1024)
        edge=self.glow([(0,WHITE,1),(.6,WHITE,1),(1,WHITE,0)],512,512,512)
        soft=self.define('mask',f'<rect width="1024" height="1024" fill="{edge}"/>',maskUnits='userSpaceOnUse',**whole)
        noise='<feTurbulence type="fractalNoise" baseFrequency=".3" numOctaves="2" seed="4"/><feColorMatrix values="2.2 0 0 0 -.6 2.2 0 0 0 -.6 2.2 0 0 0 -.6 0 0 0 0 1" result="n"/><feComposite in="SourceGraphic" in2="n" operator="arithmetic" k1=".3" k2=".85"/>'
        rough=self.define('filter',noise,filterUnits='userSpaceOnUse',color_interpolation_filters='sRGB',**whole)
        return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024"><defs>{self.defs}</defs><g mask="{soft}"><g filter="{rough}">{self.lit}</g></g>{self.body}</svg>\n'

def ring(i,part,lit=WHITE,rest=WHITE):
    """Marks all around, `part` of them lit. Clockwise from the top."""
    i.add(*(spoke(k*6,412,464,20,lit if k<part*60 else rest,1 if k<part*60 else .22) for k in range(60)))

def tile(i,half,color):
    d=''
    for k in range(96):
        c,s=cos(k/96*tau),sin(k/96*tau)
        out=lambda v: 512+half*(1 if v>0 else -1)*abs(v)**(2/4.6)
        d+=f'{"L" if d else "M"}{out(c):.1f} {out(s):.1f}'
    i.add(path(d+'Z',color))

def mast(wide=34):
    """And what it sends out."""
    return ''.join(circled(r,wide*.76,WHITE,a,y=440) for r,a in ((104,.9),(176,.45)))+line('M424 690L512 440L600 690M460 590H564',wide,WHITE)+circle(512,440,44,WHITE)

def mic(wide=34):
    return box(512,402,148,232,74,WHITE)+line('M388 448A124 124 0 0 0 636 448M512 574V668M446 668H578',wide,WHITE)

def larger(by,drawn,y=512): return f'<g transform="translate({n(512-512*by)} {n(512-y*by)}) scale({by:g})">{drawn}</g>'

def radio(i):
    tile(i,340,i.fade(('#ff4a5e','#d3123f'),(0,172),(0,852))); i.add(larger(1.24,mast(),y=506))

def sonos(i):
    # The logo is theirs, from https://simpleicons.org.
    logo='M12.988 12.36l-2.813-2.634v4.429h.837V11.7l2.813 2.633V9.905h-.837zM6.464 9.665A2.3 2.3 0 0 0 4.13 12c0 1.257 1.077 2.334 2.334 2.334A2.3 2.3 0 0 0 8.798 12a2.3 2.3 0 0 0-2.334-2.334m0 3.83A1.482 1.482 0 0 1 4.968 12c0-.838.658-1.496 1.496-1.496S7.96 11.162 7.96 12s-.658 1.496-1.496 1.496M2.694 12c-.24-.18-.54-.3-.958-.419-.838-.24-.838-.479-.838-.598 0-.24.299-.48.718-.48.36 0 .658.18.778.24l.06.06.658-.479-.06-.06s-.538-.598-1.436-.598c-.419 0-.838.12-1.137.359-.3.24-.479.598-.479.958s.18.718.479.957c.24.18.538.3.957.42.838.239.838.478.838.598 0 .239-.299.478-.718.478-.359 0-.658-.18-.778-.239l-.06-.06-.658.479.06.06s.538.598 1.436.598c.42 0 .838-.12 1.137-.359.3-.24.48-.598.48-.957 0-.36-.18-.659-.48-.958m14.843-2.334A2.3 2.3 0 0 0 15.202 12a2.337 2.337 0 0 0 2.334 2.334A2.3 2.3 0 0 0 19.87 12a2.337 2.337 0 0 0-2.334-2.334m0 3.83A1.482 1.482 0 0 1 16.04 12c0-.838.658-1.496 1.496-1.496s1.496.658 1.496 1.496-.718 1.496-1.496 1.496m3.77-1.556c.24.18.54.3.958.42.838.239.838.478.838.598 0 .239-.299.478-.718.478-.36 0-.658-.18-.778-.239h-.06l-.658.479.06.06s.538.598 1.436.598c.419 0 .838-.12 1.137-.359s.479-.598.479-.958-.18-.718-.479-.957c-.24-.18-.538-.3-.957-.42-.838-.239-.838-.478-.838-.598 0-.239.299-.478.718-.478.359 0 .658.18.778.239l.06.06.658-.479-.06-.06s-.538-.598-1.436-.598c-.42 0-.838.12-1.137.359-.3.24-.48.598-.48.957-.059.36.12.659.48.898'
    i.add(f'<g transform="translate(92 92) scale(35)">{path(logo,WHITE)}</g>')

# The logo is theirs, as they want it: https://developer.spotify.com/documentation/design
SPOTIFY='M12 0C5.4 0 0 5.4 0 12s5.4 12 12 12 12-5.4 12-12S18.66 0 12 0zm5.521 17.34c-.24.359-.66.48-1.021.24-2.82-1.74-6.36-2.101-10.561-1.141-.418.122-.779-.179-.899-.539-.12-.421.18-.78.54-.9 4.56-1.021 8.52-.6 11.64 1.32.42.18.479.659.301 1.02zm1.44-3.3c-.301.42-.841.6-1.262.3-3.239-1.98-8.159-2.58-11.939-1.38-.479.12-1.02-.12-1.14-.6-.12-.48.12-1.021.6-1.141C9.6 9.9 15 10.561 18.72 12.84c.361.181.54.78.241 1.2zm.12-3.36C15.24 8.4 8.82 8.16 5.16 9.301c-.6.179-1.2-.181-1.38-.721-.18-.601.18-1.2.72-1.381 4.26-1.26 11.28-1.02 15.721 1.621.539.3.719 1.02.419 1.56-.299.421-1.02.599-1.559.3z'

def spotify(i):
    i.add(f'<g transform="translate(212 212) scale(25)">{path(SPOTIFY,"#1ed760")}</g>')

def podcasts(i):
    # A microphone in a ring of sound.
    loud=(34+70*abs(sin(k*1.9)*cos(k*.7)) for k in range(48))
    i.add(*(spoke(k*7.5,410-v/2,410+v/2,20,'#3fe0b4') for k,v in enumerate(loud)))
    i.add(mic())

def ambiance(i):
    # Water from above, out of focus.
    for x,y,r,c in ((512,512,520,'#0f6f80'),(330,330,300,'#7fd0c8'),(680,420,280,'#06303d'),(600,600,220,'#f0c9a0'),(360,700,300,'#0a4a58'),(790,720,240,'#4fb3b0')): i.shine(c,x,y,r,.95)

def timer(i):
    # The ruler of its own screen.
    i.add(*(spoke(m*12,387,472,26,'#ff9f0a' if m<0 else WHITE,round((1 if m<0 else .62)*(1-abs(m)/10),2)) for m in range(-9,10) if m),spoke(0,336,460,34,WHITE),words('15',512,668,330,WHITE))

def alarm(i):
    ring(i,0)
    x,y=at(-75,412)
    i.add(circle(x,y,84,BLACK),circle(x,y,112,i.glow([(.3,'#ffc83d',.8),(1,'#ffc83d',0)],n(x),n(y),112)),circle(x,y,50,'#ffc83d'))
    i.add(words('07',376,594,222,WHITE),words('00',666,594,222,WHITE),*(circle(518,y,15,WHITE) for y in (477,553)))

def bulb(i,on=True):
    dark='#57503f'; cap='#d9cdb4' if on else dark
    glass='M512 262A176 176 0 0 1 636 563C610 590 598 606 594 636Q592 652 576 652H448Q432 652 430 636C426 606 414 590 388 563A176 176 0 0 1 512 262Z'
    i.add(path(glass,i.fade(('#fff6e0','#ffd37a'),(0,262),(0,652)) if on else dark))
    i.add(line('M478 636V572C478 538 430 536 430 496C430 452 490 450 512 500C534 450 594 452 594 496C594 536 546 538 546 572V636',19,'#e39a1f' if on else '#3c372b'))
    i.add(line('M458 704H566',36,cap),line('M488 756H536',36,cap))

def lights(i):
    # As many rays as it's bright.
    i.add(*(spoke(k*18,404,462,26,'#ffc24d' if k<12 else WHITE,1 if k<12 else .18) for k in range(20))); bulb(i)

def departures(i):
    # A tram on its way to the stop at the top.
    blue='#1f9bff'
    i.add(*(circle(*at(a,438),11,blue if a<286 else WHITE,1 if a<286 else .28) for a in range(12,360,12) if not 284<a<330))
    for a in (296,317):
        x,y=at(a,438)
        i.add(f'<g transform="translate({n(x)} {n(y)}) rotate({a})">',box(0,0,126,92,26,blue),*(box(k*27,-4,32,40,9,WHITE) for k in (-1,1)),'</g>')
    i.add(circle(*at(0,438),50,WHITE),circle(*at(0,438),25,BLACK),words('4',500,671,452,WHITE))

def heart(x,y,s,color):
    p=lambda dx,dy: f'{x+dx*s:.0f} {y+dy*s:.0f}'
    return path(f'M{p(0,1)}C{p(-.12,.86)} {p(-1.12,.34)} {p(-1.12,-.3)}C{p(-1.12,-.7)} {p(-.82,-.92)} {p(-.52,-.92)}C{p(-.28,-.92)} {p(-.08,-.78)} {p(0,-.58)}C{p(.08,-.78)} {p(.28,-.92)} {p(.52,-.92)}C{p(.82,-.92)} {p(1.12,-.7)} {p(1.12,-.3)}C{p(1.12,.34)} {p(.12,.86)} {p(0,1)}Z',color)

def coffee(i):
    # The cup its screen is, with a heart of milk.
    i.add(line('M690 334L759 265',104,'#d3bfa9'))
    i.lift(circle(492,532,310,i.fade(('#fffaf2','#dcc8b2'),(0,222),(0,842))),blur=18,dark=.35)
    i.add(circle(492,532,264,i.fade(('#8a4a22','#5a2a10'),(0,268),(0,796))))
    i.add(heart(492,546,142,'#f8e6cf'))

def slip(i):
    # A wall with a way out, and who has to find it.
    corner=lambda k,r: place(8+k*60,r)
    edge=lambda r,ks: 'M'+'L'.join(corner(k,r) for k in ks)
    walls=''.join(path(f'M512 512L{corner(k,820)}L{corner(k+1,820)}Z','#2c2060' if k%2 else '#171040') for k in range(6))
    i.lit=f'<rect width="1024" height="1024" fill="#171040"/>{walls}'
    sharp=lambda r,wide,a: f'<path d="{edge(r,range(3,8))}" fill="none" stroke="#a48cff" stroke-width="{wide}" stroke-opacity="{a}"/>'
    i.add(sharp(440,51,.14),sharp(404,51,.3),sharp(358,67,1))
    i.add(f'<path d="{edge(154,range(6))}Z" fill="#0b0824" stroke="#a48cff" stroke-width="31" stroke-linejoin="round"/>')
    i.add('<g transform="rotate(68 512 512)">',line('M467 297L512 252L557 297',35,WHITE),'</g>')

# What's in the corner of a cover, so it's clear which app that belongs to.
BADGES={
    'radio':circle(512,512,512,'#ef2b4a')+larger(1.5,mast(44),y=500),
    'spotify':f'<g transform="scale({1024/24:.4f})">{path(SPOTIFY,"#1ed760")}</g>',
    'podcasts':circle(512,512,512,'#12a07c')+larger(1.6,mic(44),y=476),
}

# One side of a petal, as `gfx::flower::LONG`.
LEAF=((26,88),(56,161),(88,214),(122,246),(156,255),(191,237),(224,190),(234,167),(241,140),(247,108),(252,74),(254,38),(255,0))

def assistant(i):
    """The flower from its screen, at a moment when someone talks."""
    t,level,big=.55,.6,1.5*1024/360
    paints=(('#ffc24a','#ff6a1a','#f0321e'),('#ff8a2a','#a82a58','#541440'),('#ffb35c','#fff2dd','#fffaf0'))
    petals=[]
    for k in range(13):
        own,shift=sin(k*5.3),k*2.17
        busy=.5+.5*sin(t*3.1+shift)*sin(t*1.7+shift*2)
        turn=(k/13+.012*sin(k*7)+(.1*sin(t*1.3+shift)+t*.1)/tau)*360
        long=.5+own*own*.28+level*(.12+.45*busy); wide=22.8*(.78+.14*long)*big; long*=112*big
        side=[(f*long/255,w*wide/255) for f,w in LEAF]
        out=[(0,0),*side,*((y,-x) for y,x in side[-2::-1])]
        d='M0 0'+''.join(f'Q{x:.1f} {-y:.1f} {(x+x2)/2:.1f} {-(y+y2)/2:.1f}' for (y,x),(y2,x2) in zip(out[1:],out[2:]))+'Z'
        paint,alpha=((2,.91),(0,.84),(1,.84),(0,.84))[k%4]
        petals.append(f'<path transform="translate(512 512) rotate({turn:.1f})" d="{d}" fill="{i.fade(paints[paint],(0,0),(0,-long))}" fill-opacity="{alpha}"/>')
    i.add(*petals)

def settings(i):
    teeth=''.join(f'<rect x="457" y="128" width="110" height="160" rx="17" transform="rotate({k*36} 512 512)" fill="{WHITE}"/>' for k in range(10))
    cog=i.define('mask',teeth+circled(223,180,WHITE),maskUnits='userSpaceOnUse',x=0,y=0,width=1024,height=1024)
    i.add(f'<rect width="1024" height="1024" mask="{cog}" fill="{i.fade((WHITE,"#cdd2dc"),(0,128),(0,896))}"/>')

APPS=(radio,sonos,spotify,podcasts,ambiance,timer,alarm,lights,departures,coffee,slip,assistant,settings)

if __name__=='__main__':
    into=Path(sys.argv[2]) if sys.argv[1:2]==['--into'] else None
    for app in APPS:
        icon=Icon(app.__name__); app(icon)
        to=into/f'{app.__name__}.svg' if into else APPS_AT/app.__name__/'icon.svg'
        to.write_text(icon.svg())
    # What a knob draws the rays around.
    for name in ('bulb','bulb-off'):
        icon=Icon(name); bulb(icon,name=='bulb')
        ((into or Path(__file__).parent)/f'{name}.svg').write_text(icon.svg())
    for app,drawn in BADGES.items():
        ((into or Path(__file__).parent)/f'badge-{app}.svg').write_text(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024"><rect width="1024" height="1024"/>{drawn}</svg>\n')
