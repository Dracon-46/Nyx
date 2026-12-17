#include <stdio.h>
#include <string.h>
#define T 65536
static char k[T][4]; static long long v[T]; static char usado[T]; static long long tam=0;
static unsigned h(const char*s){ unsigned x=2166136261u; for(int i=0;i<3;i++){x^=(unsigned char)s[i];x*=16777619u;} return x; }
static long long*slot(const char*s,int cria){ unsigned i=h(s)&(T-1); while(usado[i]){ if(!memcmp(k[i],s,3))return &v[i]; i=(i+1)&(T-1);} if(!cria)return 0; usado[i]=1; memcpy(k[i],s,4); tam++; v[i]=0; return &v[i]; }
static long long get(const char*s){ long long*p=slot(s,0); return p?*p:0; }
int main(void){ long long x=7; char w[4]={0};
for(long long i=0;i<2000000;i++){ x=(x*1103515245+12345)%2147483648LL; w[0]=97+x%26; w[1]=97+(x/26)%26; w[2]=97+(x/676)%26; (*slot(w,1))++; }
printf("%lld %lld %lld\n",tam,get("abc"),get("zzz")); return 0;}
