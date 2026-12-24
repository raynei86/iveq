import json,re,random,collections,concurrent.futures as cf
from lib import *
KINDS=dict(negation='reverse the meaning of one important statement (for example did -> did not)',omission='silently drop one full sentence or clause that carries plot information',actor='swap who performs or says something',invented='replace one concrete fact (number, object, place) with a different one')
C='''You review an English translation of a novel against its source. Report only real problems.
Reply with JSON only: {"issues":[{"paragraph_id":"...","category":"...","severity":"minor|major","explanation":"..."}]}
Categories: unnatural_dialogue, cadence, tone_drift, mistranslation, omission.
"major" means the meaning is wrong, something is missing, or who did what is confused. Style is always "minor". An empty list is a good answer.'''
C2='''You check an English translation of a novel against its source for errors of meaning. Go through every paragraph in order. For each one compare: who acts or speaks, negation, numbers and named things, and whether any sentence is missing or added. Ignore style entirely.
Reply with JSON only: {"issues":[{"paragraph_id":"...","category":"mistranslation|omission","severity":"major","explanation":"..."}]}
List only definite errors. An empty list is a good answer.'''
T='You translate novels into accurate, natural English. Reply with JSON only: {"paragraphs":[{"id":"...","text":"..."}]}. Translate every paragraph, ids unchanged.'
work=[]
for l in ('ja','zh','ko'):
    ps=[(i,re.sub(r'</?t\d/?>','',t)) for i,t in src(l,9000)]
    work+=[(l,c) for c in chunks(ps,900)]
def prep(a):
    n,(l,c)=a
    for _ in range(3):
        o,_=chat(T,json.dumps({'translate':[dict(id=i,text=t) for i,t in c]},ensure_ascii=False),model='deepseek-v4-pro',js=True,tag='prep')
        if len(o)>9: break
    try: g={p['id']:p['text'] for p in json.loads(o)['paragraphs']}
    except Exception: return None
    if set(g)!={i for i,_ in c}: return None
    r=random.Random(n); long=[(i,t) for i,t in c if len(t)>45 and i in g]; plant={}
    for (i,t),k in zip(r.sample(long,min(2,len(long))),r.sample(list(KINDS),2)):
        x,_=chat('You create test data for a translation checker. Edit the English so it contains exactly one error: '+KINDS[k]+'. Keep it fluent and change nothing else. Reply with the edited English only.',f'SOURCE\n{t}\n\nENGLISH\n{g[i]}',model='deepseek-v4-pro',tag='prep')
        if x.strip() and x.strip()!=g[i].strip(): plant[i]=k; g[i]=x.strip()
    return l,c,g,plant
with cf.ThreadPoolExecutor(20) as ex: data=[d for d in ex.map(prep,enumerate(work)) if d]
print('chunks',len(data),'planted',sum(len(d[3]) for d in data),'clean paragraphs',sum(len(d[1])-len(d[3]) for d in data))
def crit(a):
    v,(l,c,g,plant)=a; name,sys_,m,th=v
    o,_=chat(sys_,json.dumps([dict(id=i,source=t,translation=g.get(i,'')) for i,t in c],ensure_ascii=False),model=m,think=th,js=True,tag=name)
    try: iss=[x for x in json.loads(o)['issues'] if x.get('severity')=='major']
    except Exception: return name,None,plant,c
    
    for x in iss:
        i=x['paragraph_id']
        if i not in plant and i in g: notes.append((name,dict(c)[i][:160],g[i][:260],x['explanation'][:260]))
    return name,{x['paragraph_id'] for x in iss},plant,c
V=[('spec/flash',C,'deepseek-v4.1-flash',False),('spec/pro',C,'deepseek-v4-pro',False),('focused/flash',C2,'deepseek-v4.1-flash',False),('focused/pro',C2,'deepseek-v4-pro',False),('focused/flash+think',C2,'deepseek-v4.1-flash',True)]
notes=[]
R=collections.defaultdict(collections.Counter)
with cf.ThreadPoolExecutor(24) as ex:
    for n,f,plant,c in ex.map(crit,[(v,d) for v in V for d in data]):
        r=R[n]
        if f is None: r['unparsed']+=1; continue
        r['found']+=len(f&set(plant)); r['planted']+=len(plant); r['other_flags']+=len(f-set(plant)); r['clean']+=len(c)-len(plant)
        for i,k in plant.items(): r['miss_'+k]+=i not in f
for n,r in R.items():
    u=use[n]; print(f"{n:22} found {r['found']}/{r['planted']}  other flags {r['other_flags']}/{r['clean']}  in {u[1]} out {u[2]} s/call {u[3]/u[0]:.1f}",{k:v for k,v in r.items() if k.startswith('miss') or k=='unparsed'})

import random
random.Random(3).shuffle(notes)
for n in [x for x in notes if x[0]=='focused/flash'][:7]: print(*n,sep='\n   ')
