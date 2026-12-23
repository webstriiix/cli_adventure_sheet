"""Made-up Adventure Sheets server, for trying the app without a database."""
import json, sys, time, re
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
DELAY=float(sys.argv[2]) if len(sys.argv)>2 else 0
T="2026-01-01T00:00:00Z"
def cid(n): return "00000000-0000-0000-0000-%012d"%n
def char(n,name,**k):
    c=dict(id=cid(n),user_id=cid(99),name=name,experience_pts=0,race_id=1,subrace_id=None,background_id=1,class_id=1,
      max_hp=69,current_hp=52,temp_hp=0,inspiration=False,notes=None,death_saves_successes=0,death_saves_failures=0,
      cp=0,sp=0,ep=0,gp=13,pp=0,created_at=T,updated_at=T)
    c.update({"str":9,"dex":16,"con":19,"int":20,"wis":14,"cha":16}); c.update(k); return c
CH={c["id"]:c for c in [char(1,"Mira Thornwick",temp_hp=5),char(2,"Tobin the Exceptionally Long-Named of Nowhere",current_hp=0,max_hp=24),char(3,"[DRAFT] Untold",current_hp=7,max_hp=20)]}
def cls(i,n,d,s): return dict(id=i,name=n,source_slug="TST",hit_die=d,proficiency_saves=s,spellcasting_ability=None,caster_progression=None,weapon_proficiencies=[],armor_proficiencies=[],skill_choices={},starting_equipment={},multiclass_requirements=None,class_table=None,additional_spells=None,subclass_title=None,edition=None)
C=[cls(1,"Wizard",6,["int","wis"]),cls(2,"Fighter",10,["str","con"])]
R=[dict(id=1,name="Elf",source_id=1,source_slug="TST",size=["M"],speed=30,ability_bonuses=[],age_description=None,alignment_description=None,skill_proficiencies=None,language_proficiencies=None,trait_tags=[],entries=[])]
B=[dict(id=1,name="Sage",source_id=1,source_slug="TST",skill_proficiencies=[{"arcana":True,"history":True}],tool_proficiencies=None,language_count=0,starting_equipment=None,entries=[])]
class H(BaseHTTPRequestHandler):
    protocol_version="HTTP/1.1"
    def out(s,code,body,raw=False):
        b=body.encode() if raw else json.dumps(body).encode()
        s.send_response(code); s.send_header("content-length",str(len(b))); s.send_header("content-type","text/plain" if raw else "application/json"); s.end_headers(); s.wfile.write(b)
    def go(s):
        n=int(s.headers.get("content-length") or 0); body=json.loads(s.rfile.read(n) or b"{}") if n else {}
        p=s.path.split("?")[0].removeprefix("/api/v1"); print(s.command,p,flush=True); time.sleep(DELAY)
        if p=="/check_health": return s.out(200,"Server Good",True)
        if p=="/login":
            if body.get("password")!="secret": return s.out(401,{"error":"Wrong email or password"})
            return s.out(200,{"token":"t","user":{"id":cid(99),"username":"player","email":body["email"],"created_at":T}})
        if s.headers.get("authorization")!="Bearer t": return s.out(401,{"error":"no"})
        lists={"/classes":C,"/races":R,"/backgrounds":B,"/characters":list(CH.values())}
        if p in lists: return s.out(200,lists[p])
        if p in("/spells","/items","/feats","/subraces","/optional-features"): return s.out(200,[])
        m=re.match(r"/classes/(\w+)/TST$",p)
        if m: return s.out(200,{"class":next(c for c in C if c["name"]==m[1]),"features":[],"subclasses":[]})
        m=re.match(r"/characters/([\w-]+)(/.*)?$",p)
        if m and m[1] in CH:
            c=CH[m[1]]; t=m[2] or ""
            if not t:
                if s.command=="PUT": c.update({k:v for k,v in body.items() if k in c})
                return s.out(200,c)
            if t=="/classes": return s.out(200,[dict(class_id=1,class_name="Wizard",class_source="TST",level=5,is_primary=True,subclass_id=None,subclass_name=None),dict(class_id=2,class_name="Fighter",class_source="TST",level=3,is_primary=False,subclass_id=None,subclass_name=None)])
            if t=="/sheet": return s.out(200,dict(spellcasting=[],character_id=c["id"],name=c["name"],total_level=8,proficiency_bonus=3))
            if t=="/death-saves": c["death_saves_successes"]=body["successes"]; c["death_saves_failures"]=body["failures"]; return s.out(200,c)
            if t in("/feats","/spells","/inventory","/spell-slots","/hit-dice","/proficiencies","/weapon-masteries","/optional-features"): return s.out(200,[])
        s.out(404,{"error":"not here"})
    do_GET=do_POST=do_PUT=do_PATCH=do_DELETE=go
    def log_message(s,*a): pass
ThreadingHTTPServer(("0.0.0.0",int(sys.argv[1])),H).serve_forever()
