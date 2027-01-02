"""Draws `apps/*/icon.svg`: one thing for each app, lit from below.

    python3 assets/app-icons/draw.py [--into FOLDER]
    cargo run -p bake

An app is a function in `APPS`. The picture is 1024 wide, and a disc at most:
there's nothing behind it but light, which fades out before the edge, and so
does a place. What's in `live` is only there where nobody knows better: a knob
draws that itself, in `App::live`, as things are right now. It has the whole
screen for it, so a place there is 1024/360 of that here.

What makes these work: one large thing, from the app's own screens where there
is one, in the color that only that app has. Some have a face, and it's always
the same one. Look at them at 40 pixels and in gray.
"""
import re
import sys
from math import cos, radians, sin, tau
from pathlib import Path

WHITE='#ffffff'

APPS_AT=Path(__file__).parents[2]/'apps'
# Deeper than the app's own color, from its manifest.
DEEP={
    'radio':'#c4103a',
    'sonos':'#465066',
    'spotify':'#078a3c',
    'podcasts':'#067a80',
    'ambiance':'#2f1fb4',
    'timer':'#e85400',
    'alarm':'#cf1462',
    'lights':'#f08a00',
    'departures':'#0a52d8',
    'coffee':'#5a2e14',
    'slip':'#4a2ad0',
    'assistant':'#7a1f5c',
    'settings':'#5d6676',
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
def eyes(x,y,apart,ink):
    return ''.join(line(f'M{x+side*apart/2:g} {y-12}V{y+12}',62,ink) for side in (-1,1))
def smile(x,y,wide,ink):
    return line(f'M{x-wide/2:g} {y}Q{x} {y+wide/2:g} {x+wide/2:g} {y}',22,ink)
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
    '1':(401,'M260 8Q232 8 213 -12Q194 -32 194 -60V-546L108 -484Q88 -470 66 -474Q42 -478 30 -498Q16 -516 20 -540Q24 -563 43 -576L228 -709Q235 -714 245 -718Q254 -722 268 -722Q294 -722 310 -704Q327 -686 327 -658V-60Q327 -32 307 -12Q288 8 260 8Z'),
    '2':(548,'M100 0Q70 0 49 -20Q28 -40 28 -69Q28 -86 35 -98Q42 -111 51 -120L262 -350Q310 -400 334 -437Q358 -474 358 -512Q358 -554 332 -579Q306 -604 262 -604Q224 -604 200 -585Q174 -566 158 -539Q144 -520 122 -513Q100 -506 79 -516Q55 -527 48 -551Q42 -576 54 -602Q82 -657 138 -693Q194 -730 274 -730Q374 -730 435 -673Q497 -617 497 -526Q497 -468 468 -416Q438 -364 384 -308L214 -121L214 -120H452Q477 -120 495 -102Q512 -84 512 -60Q512 -36 495 -18Q477 0 452 0Z'),
    '3':(549,'M274 14Q207 14 161 -6Q115 -26 85 -58Q56 -90 43 -122Q33 -148 42 -173Q52 -198 74 -207Q96 -217 117 -210Q138 -203 150 -181Q158 -162 173 -144Q188 -126 210 -115Q232 -104 266 -104Q312 -104 344 -134Q376 -164 376 -213Q376 -262 343 -290Q310 -319 252 -319H234Q213 -319 198 -334Q183 -350 183 -371Q183 -392 198 -407Q213 -422 234 -422H249Q300 -422 329 -449Q358 -476 358 -518Q358 -560 331 -586Q305 -611 262 -611Q235 -611 216 -603Q198 -596 185 -582Q172 -568 162 -550Q150 -532 128 -526Q106 -520 86 -531Q64 -542 57 -566Q50 -591 64 -615Q80 -646 109 -672Q138 -698 178 -714Q218 -730 275 -730Q370 -730 430 -679Q489 -628 489 -544Q489 -488 461 -445Q432 -403 382 -386V-384Q442 -366 479 -320Q515 -273 515 -206Q515 -112 448 -49Q380 14 274 14Z'),
    '4':(584,'M408 7Q382 7 363 -12Q344 -31 344 -57V-197L348 -221V-601L405 -550H346L156 -253H396L427 -254H502Q526 -254 543 -238Q560 -220 560 -197Q560 -174 543 -157Q526 -140 502 -140H92Q62 -140 41 -159Q20 -178 20 -207Q20 -218 23 -228Q26 -238 34 -250L314 -684Q324 -702 344 -713Q364 -724 386 -724Q423 -724 447 -699Q471 -674 471 -638V-57Q471 -30 452 -12Q434 7 408 7Z'),
    '5':(570,'M284 14Q220 14 173 -6Q126 -26 94 -60Q64 -92 50 -129Q38 -156 48 -181Q58 -206 82 -216Q104 -225 126 -218Q147 -211 158 -190Q167 -168 182 -148Q198 -130 222 -118Q246 -106 282 -106Q330 -106 366 -140Q401 -175 401 -230Q401 -286 367 -319Q333 -352 281 -352Q251 -352 232 -344Q212 -336 197 -319Q181 -304 158 -302Q135 -300 112 -310Q89 -320 76 -342Q63 -366 67 -396L96 -639Q100 -672 125 -694Q150 -716 183 -716H440Q464 -716 482 -698Q500 -681 500 -656Q500 -632 482 -614Q464 -597 440 -597H202L180 -418L182 -418Q205 -436 238 -447Q270 -458 315 -458Q412 -458 473 -394Q535 -330 535 -231Q535 -124 464 -55Q392 14 284 14Z'),
    '6':(570,'M288 13Q176 13 104 -55Q32 -124 32 -230Q32 -286 55 -341Q78 -396 132 -468L296 -690Q313 -712 339 -717Q365 -722 387 -706Q410 -691 414 -664Q418 -638 400 -616L277 -453L278 -452Q288 -457 304 -460Q320 -463 337 -463Q424 -463 484 -400Q544 -337 544 -238Q544 -129 471 -58Q398 13 288 13ZM288 -106Q342 -106 379 -141Q415 -176 415 -232Q415 -288 379 -323Q344 -358 289 -358Q232 -358 197 -323Q162 -288 162 -232Q162 -177 198 -141Q236 -106 288 -106Z'),
    '9':(570,'M284 -729Q396 -729 467 -661Q538 -592 538 -486Q538 -430 515 -375Q492 -320 438 -248L275 -26Q258 -4 232 1Q206 6 184 -10Q160 -25 157 -52Q153 -78 171 -100L294 -263L293 -264Q282 -259 266 -256Q250 -253 234 -253Q146 -253 86 -316Q26 -379 26 -478Q26 -587 100 -658Q172 -729 284 -729ZM282 -610Q228 -610 192 -575Q156 -540 156 -484Q156 -428 191 -393Q227 -358 282 -358Q338 -358 374 -393Q410 -428 410 -484Q410 -539 372 -575Q336 -610 282 -610Z'),
}
def words(text,x,y,size,color):
    k=size/1000; x-=sum(GLYPHS[c][0] for c in text)*k/2; out=''
    for c in text:
        out+=f'<path fill="{color}" transform="translate({x:.1f} {y}) scale({k:g})" d="{GLYPHS[c][1]}"/>'; x+=GLYPHS[c][0]*k
    return out

class Icon:
    """Lit from below in its own color. Whatever's added later is on top."""
    def __init__(self,app):
        self.deep=DEEP[app]
        self.color=re.search(r'^color = "(.*)"',(APPS_AT/app/'app.toml').read_text(),re.M)[1]
        self.defs=self.lit=self.body=''; self.count=0
        self.shine(self.deep,512,980,820,.8); self.shine(self.color,512,1120,600,.5)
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
    def live(self,draw):
        self.add('<g id="live">'); draw(); self.add('</g>')
    def horizon(self,*parts):
        """A place, which is gone before there's an edge."""
        whole=dict(x=0,y=0,width=1024,height=1024)
        seen=self.glow([(0,WHITE,1),(.72,WHITE,1),(1,WHITE,0)],512,512,500)
        soft=self.define('mask',f'<rect width="1024" height="1024" fill="{seen}"/>',maskUnits='userSpaceOnUse',**whole)
        self.add(f'<g mask="{soft}">',*parts,'</g>')
    def svg(self):
        """The light goes first, with a fine grain and no edge."""
        whole=dict(x=0,y=0,width=1024,height=1024)
        edge=self.glow([(0,WHITE,1),(.78,WHITE,1),(1,WHITE,0)],512,512,512)
        soft=self.define('mask',f'<rect width="1024" height="1024" fill="{edge}"/>',maskUnits='userSpaceOnUse',**whole)
        noise='<feTurbulence type="fractalNoise" baseFrequency=".3" numOctaves="2" seed="4"/><feColorMatrix values="2.2 0 0 0 -.6 2.2 0 0 0 -.6 2.2 0 0 0 -.6 0 0 0 0 1" result="n"/><feComposite in="SourceGraphic" in2="n" operator="arithmetic" k1=".3" k2=".85"/>'
        rough=self.define('filter',noise,filterUnits='userSpaceOnUse',color_interpolation_filters='sRGB',**whole)
        return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024"><defs>{self.defs}</defs><g mask="{soft}"><g filter="{rough}">{self.lit}</g></g>{self.body}</svg>\n'

def radio(i):
    # A mast, and what it sends out.
    i.add(*(circle(512,336,r,i.color,a) for r,a in ((300,.2),(214,.24),(130,.34))))
    i.horizon(ellipse(512,1080,620,300,i.fade(('#b0123f','#b0123f00'),(0,780),(0,990))))
    i.lift(line('M342 826L512 350L682 826',72,i.fade((WHITE,'#ffe3d8'),(0,330),(0,850))),line('M593 578L392 684L668 786',50,'#fff0ea'),blur=14,dark=.3)
    i.lift(circle(512,336,96,'#ffd25a'),down=6,dark=.3)

def sonos(i):
    # Two that play together.
    i.add(ellipse(518,806,330,40,i.glow([(0,'#000000',.45),(1,'#000000',0)],518,806,330)))
    ink='#28303f'
    for x,y,w,h in ((240,206,336,594),(556,446,238,354)):
        middle,low=x+w/2,y+h-w/2
        i.lift(f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{w*.24:g}" fill="{i.fade((WHITE,"#c6cfde"),(0,y),(0,y+h))}"/>',blur=20,dark=.35)
        i.add(circle(middle,y+h*.25,w*.145,ink),*(circle(middle,low,w*r,c) for r,c in ((.33,ink),(.2,'#4a566b'),(.1,ink))))

def spotify(i):
    # A record. The logo is theirs, as they want it: https://developer.spotify.com/documentation/design
    logo='M12 0C5.4 0 0 5.4 0 12s5.4 12 12 12 12-5.4 12-12S18.66 0 12 0zm5.521 17.34c-.24.359-.66.48-1.021.24-2.82-1.74-6.36-2.101-10.561-1.141-.418.122-.779-.179-.899-.539-.12-.421.18-.78.54-.9 4.56-1.021 8.52-.6 11.64 1.32.42.18.479.659.301 1.02zm1.44-3.3c-.301.42-.841.6-1.262.3-3.239-1.98-8.159-2.58-11.939-1.38-.479.12-1.02-.12-1.14-.6-.12-.48.12-1.021.6-1.141C9.6 9.9 15 10.561 18.72 12.84c.361.181.54.78.241 1.2zm.12-3.36C15.24 8.4 8.82 8.16 5.16 9.301c-.6.179-1.2-.181-1.38-.721-.18-.601.18-1.2.72-1.381 4.26-1.26 11.28-1.02 15.721 1.621.539.3.719 1.02.419 1.56-.299.421-1.02.599-1.559.3z'
    i.add(circle(512,512,452,'#17191a'))
    i.add(*(f'<path d="M512 512L{place(a-17,452)}A452 452 0 0 1 {place(a+17,452)}Z" fill="{i.glow([(0,WHITE,0),(.6,WHITE,.13),(1,WHITE,.05)],512,512,452)}"/>' for a in (38,218)))
    i.add(*(circled(r,5,'#000000',.55) for r in range(306,450,24)))
    i.add(f'<g transform="translate(266 266) scale(20.5)">{path(logo,i.color)}</g>')

def podcasts(i):
    i.lift(path('M512 158C722 158 842 288 842 456C842 628 716 752 512 752C466 752 428 746 392 734C346 782 280 816 214 818C242 774 256 722 250 664C204 608 182 538 182 456C182 288 302 158 512 158Z',i.fade((WHITE,'#c9f7ef'),(0,158),(0,818))),blur=22,dark=.3)
    shades=(i.color,'#0ea99b',i.deep,'#0ea99b',i.color)
    i.add(*(box(512+(k-2)*100,456,58,h,29,c) for k,(h,c) in enumerate(zip((130,250,360,220,110),shades))))

def ambiance(i):
    ink='#6a4a26'
    i.add(*(circle(x,y,r,WHITE,.9) for x,y,r in ((196,300,16),(824,250,20),(880,452,12),(312,160,11))))
    i.lift(circle(520,470,288,i.fade(('#fffbe6','#ffdf8c'),(0,182),(0,758))),down=0,blur=46,dark=.5,color='#ffe9a0')
    i.add(*(circle(x,y,r,'#f3cf78',.6) for x,y,r in ((670,332,42),(732,440,24),(380,282,26))))
    i.add(*(line(f'M{x-48} 462Q{x} 514 {x+48} 462',22,ink) for x in (414,612)),ellipse(513,562,23,19,ink))
    i.horizon(path('M60 990V816A130 130 0 0 1 292 740A150 150 0 0 1 566 738A134 134 0 0 1 742 758A128 128 0 0 1 964 816V990Z',i.fade(('#c9c0ff','#8a78f6','#8a78f600'),(0,660),(0,985))))

def timer(i):
    i.add(*(spoke(k*6,350 if k%5==0 else 382,436,20,WHITE,.3) for k in range(1,60)))
    i.lift(line('M512 66V250',44,i.color),down=5,blur=10,dark=.5)
    def left():
        i.add(*(spoke(k*6,350 if k%5==0 else 382,436,20,'#ffd9a0') for k in range(1,16)))
        i.lift(words('15',512,680,440,WHITE),blur=16,dark=.3)
    i.live(left)

def alarm(i):
    # Up, or still asleep when none is set.
    ink='#7a2a10'
    i.lift('<g transform="translate(0 90)">',*(spoke(a,336,404,46,'#ffe98f') for a in (-90,-64,-38,-12.5,12.5,38,64,90)),circle(512,512,270,i.fade(('#fff0a0','#ffb52e'),(0,242),(0,700))),'</g>',down=0,blur=36,dark=.5,color='#ffb04a')
    i.add(smile(512,622,96,ink),*(ellipse(x,612,36,23,'#ff9a5c') for x in (364,660)))
    i.horizon(ellipse(280,1010,520,270,i.fade(('#c01c68','#a3185a','#a3185a00'),(0,740),(0,990))),ellipse(810,1040,490,260,i.fade(('#8c1459','#7d1150','#7d115000'),(0,780),(0,990))))
    i.live(lambda: i.add(eyes(512,546,204,ink)))

def lights(i):
    # A knob draws over the glass when there's no light.
    i.shine('#ffb51c',512,640,470,.9)
    i.horizon(line('M512 20V230',26,'#a85a10'))
    glass=i.fade((WHITE,'#ffe99a'),(0,400),(0,868))
    i.lift(circle(512,668,200,glass),line('M512 470V580',176,glass),down=0,blur=44,dark=.7,color='#ffe07a')
    i.add(path('M418.1 398.2V298A93.9 93.9 0 0 1 605.9 298V398.2Z',i.fade(('#a85a10','#6b3200'),(0,204),(0,300))))
    i.add(line('M458 420V604Q458 664 485 664Q512 664 512 622Q512 664 539 664Q566 664 566 604V420',20,'#f0a12a'))

def departures(i):
    ink='#0b2a66'
    i.horizon(line('M372 800L240 1010M652 800L784 1010',28,'#7fc4ff',.5),line('M316 896H708M276 956H748',20,'#7fc4ff',.35))
    i.add(line('M440 104L512 162L584 104M420 102H604',20,'#7fc4ff'))
    i.lift(path('M352 160H672A98 98 0 0 1 770 256L792 714A112 112 0 0 1 680 832H344A112 112 0 0 1 232 714L254 256A98 98 0 0 1 352 160Z',i.fade((WHITE,'#cfe6ff'),(0,160),(0,832))),blur=22,dark=.35)
    i.add(box(512,218,216,30,15,i.color),box(512,396,444,294,66,ink),circle(330,674,48,'#ffd25a'),circle(694,674,48,'#ffd25a'),smile(512,670,130,ink))
    i.live(lambda: i.add(words('4',512,506,310,'#ffd25a')))

def coffee(i):
    ink='#4a2411'
    for x,y,a in ((176,330,-30),(826,232,35),(890,486,-20),(284,158,20)):
        i.add(f'<g transform="translate({x} {y}) rotate({a})">',ellipse(0,0,42,58,'#b9743f'),line('M0 -44Q16 0 0 44',10,ink),'</g>')
    i.add(circled(98,56,'#c9b7a4',x=742,y=650),box(484,520,510,130,46,'#c9b7a4'),box(484,526,462,90,32,ink))
    i.lift(circle(484,404,194,i.fade(('#ffb04a','#f07c1c'),(0,210),(0,598))),dark=.25)
    i.add(eyes(484,390,164,ink),smile(484,462,80,ink))
    i.lift(path('M229 542H739V716A158 158 0 0 1 581 874H387A158 158 0 0 1 229 716Z',i.fade(('#fffaf2','#e6d4be'),(0,542),(0,874))),blur=18,dark=.35)

def slip(i):
    ring=lambda r,a,b: 'M'+'L'.join(place(30+60*k,r) for k in range(a,b+1))
    i.lift(line(ring(408,0,5),80,i.fade(('#f1edff','#b7a3ff',i.color),(0,120),(0,904))),blur=18,dark=.35)
    i.lift(line(ring(256,2,6),58,i.color),blur=12,dark=.25)
    i.lift(path(rounded([(512,388),(630,620),(512,568),(394,620)],34),'#ffd25a'),down=6,blur=12,dark=.35)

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
    i.lift(*petals,blur=22,dark=.35)

def settings(i):
    cog=''.join(spoke(k*36,300,402,114,WHITE) for k in range(10))+circled(282,148,WHITE)
    i.lift(f'<rect width="1024" height="1024" mask="{i.define("mask",cog,maskUnits="userSpaceOnUse",x=0,y=0,width=1024,height=1024)}" fill="{i.fade((WHITE,"#a3adbf"))}"/>',down=10,blur=20,dark=.45)
    i.lift(circle(512,512,86,WHITE),down=6,blur=10,dark=.35)

APPS=(radio,sonos,spotify,podcasts,ambiance,timer,alarm,lights,departures,coffee,slip,assistant,settings)

if __name__=='__main__':
    into=Path(sys.argv[2]) if sys.argv[1:2]==['--into'] else None
    for app in APPS:
        icon=Icon(app.__name__); app(icon)
        to=into/f'{app.__name__}.svg' if into else APPS_AT/app.__name__/'icon.svg'
        to.write_text(icon.svg())
