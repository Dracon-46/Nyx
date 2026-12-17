#include <stdio.h>
#include <stdlib.h>
int main(void){ long long n=400; double*a=malloc(n*n*8),*b=malloc(n*n*8),*c=malloc(n*n*8);
for(long long i=0;i<n*n;i++){a[i]=(double)(i%7)*0.5;b[i]=(double)(i%5)*0.25;c[i]=0.0;}
for(long long i=0;i<n;i++)for(long long k=0;k<n;k++){double x=a[i*n+k];for(long long j=0;j<n;j++)c[i*n+j]+=x*b[k*n+j];}
double s=0.0; for(long long i=0;i<n*n;i++)s+=c[i]; printf("%lld\n",(long long)s); return 0;}
