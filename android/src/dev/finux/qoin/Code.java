package dev.finux.qoin;
import java.nio.charset.StandardCharsets;

/** Version 4-L, one Reed-Solomon block, byte mode, mask 0. */
final class Code {
    final boolean[][] grid=new boolean[33][33], fixed=new boolean[33][33];
    void set(int x,int y,boolean v){if(x>=0&&x<33&&y>=0&&y<33){grid[y][x]=v;fixed[y][x]=true;}}
    void mark(int x,int y,int size){
        for(int i=-size;i<=size;i++) for(int j=-size;j<=size;j++){
            int r=Math.max(Math.abs(i),Math.abs(j));
            set(x+i,y+j,size==4 ? r!=4 && r!=2 : r!=1);
        }
    }
    static int mul(int x,int y){
        int z=0;
        while(y>0){if((y&1)!=0) z^=x; y>>=1; x<<=1; if(x>255)x^=285;}
        return z;
    }
    Code(String lock){
        if(!lock.matches("[0-9a-f]{64}")) throw new IllegalArgumentException();
        byte[] src=("QME1:M:1337:"+lock).getBytes(StandardCharsets.US_ASCII);
        int[] data=new int[100], poly=new int[21]; poly[0]=1;
        data[0]=64|(src.length>>4); data[1]=(src.length&15)<<4;
        for(int i=0;i<src.length;i++){data[i+1]|=(src[i]&255)>>4; data[i+2]=(src[i]&15)<<4;}
        for(int i=src.length+2;i<80;i++)data[i]=((i-src.length)%2==0)?236:17;
        for(int i=0,a=1;i<20;i++,a=mul(a,2))
            for(int j=i+1;j>0;j--) poly[j]^=mul(a,poly[j-1]);
        int[] tmp=data.clone();
        for(int i=0;i<80;i++) for(int j=1;j<=20;j++) tmp[i+j]^=mul(tmp[i],poly[j]);
        System.arraycopy(tmp,80,data,80,20);
        for(int i=0;i<33;i++){set(i,6,i%2==0);set(6,i,i%2==0);}
        mark(3,3,4);mark(29,3,4);mark(3,29,4);mark(26,26,2);
        for(int i=0;i<15;i++){
            boolean v=((0x77c4>>i)&1)!=0;
            if(i<=7)set(8,i<6?i:i+1,v); else set(i==8?7:14-i,8,v);
            if(i<8)set(32-i,8,v);else set(8,18+i,v);
        }
        set(8,25,true);
        int n=0;
        for(int right=32;right>0;right-=2){
            if(right==6)right--;
            for(int k=0;k<33;k++)for(int j=0;j<2;j++){
                int x=right-j,y=((right+1)&2)==0 ? 32-k:k;
                if(fixed[y][x])continue;
                boolean v=n<800 && ((data[n/8]>>(7-n%8))&1)!=0;
                grid[y][x]=v^((x+y)%2==0); n++;
            }
        }
        if(n!=807)throw new IllegalStateException();
    }
}
