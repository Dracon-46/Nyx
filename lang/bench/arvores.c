#include <stdio.h>
#include <stdlib.h>
typedef struct N{struct N*e,*d;}N;
static N*cria(int d){ N*n=malloc(sizeof(N)); if(d==0){n->e=n->d=0;return n;} n->e=cria(d-1); n->d=cria(d-1); return n; }
static long long conta(N*t){ if(!t->e)return 1; return 1+conta(t->e)+conta(t->d); }
static void solta(N*t){ if(t->e){solta(t->e);solta(t->d);} free(t); }
int main(void){ int maxd=14; long long total=0;
for(int d=4;d<=maxd;d+=2){ long long it=1LL<<(maxd-d+4); for(long long i=0;i<it;i++){ N*t=cria(d); total+=conta(t); solta(t);} }
printf("%lld\n",total); return 0;}
