# The weights of the ONNX files as one plain file: names and shapes as JSON, then the numbers (f32, little endian).
import onnx,json,re,struct,numpy as np
from onnx import numpy_helper as nh
out=[]
def order(t): m=re.search(r'_(\d+)$',t.name); return int(m.group(1)) if m else -1
def take(f,pre,blocks,enc):
    m=onnx.load(f); T={t.name:nh.to_array(t) for t in m.graph.initializer}
    for n,a in T.items():
        if n.startswith(pre): out.append((n.replace('textDecoder.','d.').replace('audioEncoder.','e.'),a))
    rest=sorted([t for t in m.graph.initializer if re.match(r'onnx::(Add|MatMul|Conv)_',t.name) and np.prod(t.dims)>300],key=order)
    names=[(t.name.split('::')[1].split('_')[0],T[t.name]) for t in rest]
    i=0
    if enc:
        for c in ('conv1','conv2'): out.append((f'e.{c}.w',names[i][1])); out.append((f'e.{c}.b',names[i+1][1])); i+=2
    p='e' if enc else 'd'
    for b in range(4):
        def pair(n):
            nonlocal i
            assert names[i][0]=='Add' and names[i+1][0]=='MatMul',(n,names[i][0]); out.append((f'{p}.{b}.{n}.b',names[i][1])); out.append((f'{p}.{b}.{n}.w',names[i+1][1])); i+=2
        pair('q'); assert names[i][0]=='MatMul'; out.append((f'{p}.{b}.k.w',names[i][1])); i+=1; pair('v'); pair('o')
        if not enc: pair('xq'); pair('xo')
        pair('m1'); pair('m2')
    print(f,'left',[(k,a.shape) for k,a in names[i:]]); return names[i:]
left=take('tiny/tiny.en-encoder.onnx','audioEncoder.',4,True)
take('tiny/tiny.en-decoder.onnx','textDecoder.',4,False)
# cross attention: key (no bias) and value of each decoder block live in the encoder file
i=0
for b in range(4):
    ks=[]
    k=left[i]; i+=1; assert k[0]=='MatMul'; out.append((f'd.{b}.xk.w',k[1]))
    a=left[i]; w=left[i+1]; i+=2; assert a[0]=='Add'; out.append((f'd.{b}.xv.b',a[1])); out.append((f'd.{b}.xv.w',w[1]))
print('unused',len(left)-i)
head=[];off=0;blob=b''
for n,a in out:
    a=a.astype('<f4'); head.append([n,list(a.shape),off]); blob+=a.tobytes(); off+=a.size
j=json.dumps(head).encode(); open('tiny.weights','wb').write(struct.pack('<I',len(j))+j+blob); print(len(out),'tensors',len(blob)//1048576,'MB')
import base64
toks=[b'']*51864
for l in open('tiny/tiny.en-tokens.txt'):
    b,i=l.split(); toks[int(i)]=base64.b64decode(b)
open('tiny.tokens','wb').write(b''.join(struct.pack('<H',len(t))+t for t in toks))
