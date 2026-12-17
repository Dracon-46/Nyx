#include <stdio.h>
int main(void){ long long melhor=0,quem=0; for(long long n=1;n<3000000;n++){ long long x=n,p=0; while(x!=1){ if(x%2==0) x=x/2; else x=3*x+1; p++; } if(p>melhor){melhor=p;quem=n;} } printf("%lld\n%lld\n",quem,melhor); return 0;}
