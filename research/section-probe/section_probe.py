"""Exploratory cross-section medoid benchmark, not a CAD generator."""
import argparse
import numpy as np
import pathlib
import struct
from scipy.spatial.distance import cdist
def stl(p):
    data=p.read_bytes()
    n=struct.unpack_from('<I',data,80)[0]
    assert len(data)==84+50*n
    typ=np.dtype([('normal','<f4',(3,)),('tri','<f4',(3,3)),('attr','<u2')])
    return np.frombuffer(data,dtype=typ,offset=84,count=n)['tri'].astype(float)

def raster(t,axis,n,nz):
    t=t[:,:,[i for i in range(3) if i!=axis]+[axis]]
    lo=t.min(axis=(0,1));hi=t.max(axis=(0,1))
    # Offset from exact tessellation levels to avoid ambiguous intersections.
    x=lo[0]+(np.arange(n)+0.471)*(hi[0]-lo[0])/n
    y=lo[1]+(np.arange(n)+0.419)*(hi[1]-lo[1])/n
    z=lo[2]+(np.arange(nz)+0.537)*(hi[2]-lo[2])/nz
    zmin=t[:,:,2].min(axis=1);zmax=t[:,:,2].max(axis=1)
    out=np.zeros((nz,n,n),bool)
    for i,zz in enumerate(z):
        tt=t[(zmin<zz)&(zmax>zz)]
        if len(tt)==0: continue
        a=tt.reshape(-1,3)
        b=np.roll(tt,-1,axis=1).reshape(-1,3)
        sel=(a[:,2]<zz)!=(b[:,2]<zz)
        a,b=a[sel],b[sel]
        xy=a[:,:2]+((zz-a[:,2])/(b[:,2]-a[:,2]))[:,None]*(b[:,:2]-a[:,:2])
        assert len(xy)%2==0
        # Each crossed triangle contributes two points in consecutive order.
        a,b=xy[0::2],xy[1::2]
        for j,yy in enumerate(y):
            sel=(a[:,1]<yy)!=(b[:,1]<yy)
            aa,bb=a[sel],b[sel]
            hits=np.sort(aa[:,0]+(yy-aa[:,1])*(bb[:,0]-aa[:,0])/(bb[:,1]-aa[:,1]))
            out[i,j]=np.searchsorted(hits,x,side='right')%2==1
    return out, np.prod(hi-lo)/(n*n*nz)

def optimize(v,ks=(1,2,4,8)):
    train=v[::2].reshape(len(v)//2,-1)
    test=v[1::2].reshape(len(v)//2,-1)
    n=len(train)
    d=cdist(train,train,'hamming')
    cost=np.zeros((n,n+1));med=np.zeros((n,n+1),int)
    for i in range(n):
        for j in range(i+1,n+1):
            # pick an actually observed cross-section (not a synthetic majority bitmap)
            c=d[i:j,i:j].sum(axis=0)
            med[i,j]=i+np.argmin(c);cost[i,j]=c.min()
    dp=np.full((max(ks)+1,n+1),np.inf);dp[0,0]=0
    prev=np.zeros_like(dp,int)
    for k in range(1,max(ks)+1):
        for j in range(k,n+1):
            vals=dp[k-1,k-1:j]+cost[k-1:j,j]
            idx=k-1+np.argmin(vals)
            dp[k,j]=vals.min();prev[k,j]=idx
    results={}
    for k in ks:
        pred=np.zeros_like(test)
        j=n
        for kk in range(k,0,-1):
            i=prev[kk,j];pred[i:j]=train[med[i,j]];j=i
        inter=np.count_nonzero(pred&test); union=np.count_nonzero(pred|test)
        verr=100*(pred.sum()-test.sum())/test.sum()
        results[k]=(100*inter/union,verr)
    return results

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=pathlib.Path)
    parser.add_argument("--xy", type=int, default=256)
    parser.add_argument("--slices", type=int, default=128)
    args = parser.parse_args()
    if args.xy < 8 or args.slices < 16 or args.slices % 2:
        parser.error("xy >= 8, slices >= 16 and even")
    for p in sorted(args.directory.glob("*.stl")):
        t=stl(p)
        vol=abs(np.einsum('ij,ij->i',t[:,0],np.cross(t[:,1],t[:,2])).sum()/6)
        print(p.name, 'triangles',len(t),'mesh volume',round(vol,2),flush=True)
        by={}
        for axis in range(3):
            v,cell=raster(t,axis,args.xy,args.slices)
            err=100*(cell*v.sum()-vol)/vol
            by[axis]=optimize(v)
            print('  ', 'XYZ'[axis], 'occupancy volume err:',round(err,2),'test (IoU%, signed volume err%)', {k:tuple(round(a,2) for a in val) for k,val in by[axis].items()},flush=True)
        print('  best axis per k', {k:('XYZ'[max(by,key=lambda a:by[a][k][0])],round(max(by[a][k][0] for a in by),2)) for k in [1,2,4,8]},flush=True)

if __name__ == "__main__":
    main()
