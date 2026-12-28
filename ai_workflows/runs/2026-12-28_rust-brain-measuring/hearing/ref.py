import onnxruntime as ort,numpy as np,wave,sys,base64,time
def load(p):
    w=wave.open(p); a=np.frombuffer(w.readframes(w.getnframes()),np.int16).astype(np.float32)/32768; r=w.getframerate()
    if r!=16000: a=np.interp(np.arange(0,len(a),r/16000),np.arange(len(a)),a).astype(np.float32)
    return a
def mels():
    def hz2mel(f): f=np.asarray(f,float); return np.where(f>=1000,15+np.log(np.maximum(f,1e-9)/1000)/(np.log(6.4)/27),f/(200/3))
    def mel2hz(m): return np.where(m>=15,1000*np.exp((np.log(6.4)/27)*(m-15)),m*(200/3))
    pts=mel2hz(np.linspace(hz2mel(0),hz2mel(8000),82)); fr=np.linspace(0,8000,201); fb=np.zeros((80,201))
    for i in range(80):
        l,c,h=pts[i:i+3]; fb[i]=np.maximum(0,np.minimum((fr-l)/(c-l),(h-fr)/(h-c)))*2/(h-l)
    return fb.astype(np.float32)
FB=mels()
def mel(a,pad):
    a=np.concatenate([a,np.zeros(pad,np.float32)]); a=np.pad(a,200,mode='reflect'); win=np.hanning(401)[:-1]
    n=(len(a)-400)//160+1; f=np.stack([a[i*160:i*160+400]*win for i in range(n)]); p=np.abs(np.fft.rfft(f,axis=1))**2; p=p[:-1]
    m=np.log10(np.maximum(FB@p.T,1e-10)); m=np.maximum(m,m.max()-8); return ((m+4)/4).astype(np.float32)
tok={}
for l in open('tiny/tiny.en-tokens.txt'):
    b,i=l.split(); tok[int(i)]=base64.b64decode(b)
so=ort.SessionOptions(); so.intra_op_num_threads=1
enc=ort.InferenceSession('tiny/tiny.en-encoder.onnx',so); dec=ort.InferenceSession('tiny/tiny.en-decoder.onnx',so)
if __name__=='__main__':
  for p in sys.argv[1:]:
    a=load(p); t=time.time(); m=mel(a,8000 if len(a)<464000 else 0); m=m[:,:m.shape[1]//2*2]; k,v=enc.run(None,{'mel':m[None]}); te=time.time()-t
    sk=np.zeros((4,1,448,384),np.float32); sv=sk.copy(); ids=[]; cur=[50257,50362]; off=0
    while len(ids)<120:
        lg,sk,sv=dec.run(None,{'tokens':np.array([cur],np.int64),'in_n_layer_self_k_cache':sk,'in_n_layer_self_v_cache':sv,'n_layer_cross_k':k,'n_layer_cross_v':v,'offset':np.array([off],np.int64)})
        off+=len(cur); x=lg[0,-1]; x[50257:]=-1e9
        if not ids: x[220]=-1e9; x[50256]=-1e9
        i=int(x.argmax())
        if i==50256: break
        ids.append(i); cur=[i]
    print(p.split('/')[-1],round(len(a)/16000,1),'s audio; encoder',round(te,2),'all',round(time.time()-t,2),'|',b''.join(tok[i] for i in ids).decode('utf8','replace'))
