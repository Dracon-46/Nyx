#include <stdio.h>
#include <stdlib.h>
#include <stdbool.h>
int main(void){ long long n=50000000; bool*eh=malloc(n+1); for(long long i=0;i<=n;i++)eh[i]=true; eh[0]=eh[1]=false;
for(long long i=2;i*i<=n;i++) if(eh[i]) for(long long j=i*i;j<=n;j+=i) eh[j]=false;
long long c=0; for(long long k=0;k<=n;k++) if(eh[k]) c++; printf("%lld\n",c); return 0;}
