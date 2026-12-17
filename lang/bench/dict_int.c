#include <stdio.h>
#include <stdlib.h>
#define B 21
#define T (1u<<B)
static long long *k,*v; static char*u; static long long tam=0;
static unsigned h(long long x){ return (unsigned)(((unsigned long long)x*0x9E3779B97F4A7C15ull)>>(64-B)); }
static long long*slot(long long x,int cria){ unsigned i=h(x); while(u[i]){ if(k[i]==x)return &v[i]; i=(i+1)&(T-1);} if(!cria)return 0; u[i]=1;k[i]=x;v[i]=0;tam++; return &v[i]; }
static long long get(long long x,long long p){ long long*q=slot(x,0); return q?*q:p; }
int main(void){ k=malloc(T*8); v=malloc(T*8); u=calloc(T,1);
for(long long i=0;i<2000000;i++){ long long x=(i*7919)%1000003; long long g=get(x,0); *slot(x,1)=g+1; }
long long s=0; for(long long i=0;i<1000003;i++) s+=get(i,0)*(i%7);
printf("%lld %lld\n",tam,s); return 0;}
