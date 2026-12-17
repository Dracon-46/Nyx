#include <stdio.h>
#include <stdlib.h>
#include <string.h>
int main(void){ size_t cap=16,n=0; char*s=malloc(cap); char b[32];
for(long long i=0;i<300000;i++){ int m=sprintf(b,"%lld",i); if(n+m>cap){ while(n+m>cap)cap*=2; s=realloc(s,cap);} memcpy(s+n,b,m); n+=m; }
long long c=0; for(size_t i=0;i<n;i++) if(s[i]=='7')c++;
printf("%zu %lld\n",n,c); return 0;}
